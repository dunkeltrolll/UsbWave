#include "AudioEngine.h"

#include <android/log.h>
#include <cmath>
#include <cstring>
#include <oboe/OboeExtensions.h>
#include <thread>

#define LOG_TAG "AudioShareEngine"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

AudioEngine::~AudioEngine() {
    stop();
}

bool AudioEngine::start() {
    std::lock_guard<std::mutex> lock(streamMutex_);
    if (running_.load(std::memory_order_acquire) && stream_) {
        return true;
    }
    isBuffering_ = true;
    hasResampleFrame_ = false;
    fracPos_ = 0.0;
    isBufferingAtomic_.store(true, std::memory_order_relaxed);
    ringBuffer_.requestClear();
    if (!openStreamLocked()) {
        return false;
    }
    running_.store(true, std::memory_order_release);
    return true;
}

void AudioEngine::stop() {
    running_.store(false, std::memory_order_release);
    std::lock_guard<std::mutex> lock(streamMutex_);
    if (stream_) {
        stream_->requestStop();
        stream_->close();
        stream_.reset();
    }
    lastFillFrames_.store(0, std::memory_order_relaxed);
}

void AudioEngine::resetBuffer() {
    ringBuffer_.requestClear();
}

void AudioEngine::resetStats() {
    underruns_.store(0, std::memory_order_relaxed);
    drops_.store(0, std::memory_order_relaxed);
    minFillFrames_.store(0xFFFFFFFFu, std::memory_order_relaxed);
    maxFillFrames_.store(0, std::memory_order_relaxed);
    lastResumeFillUs_.store(0, std::memory_order_relaxed);
}

void AudioEngine::setTargetBufferMs(uint32_t targetMs) {
    if (targetMs < kMinTargetMs) targetMs = kMinTargetMs;
    if (targetMs > kMaxTargetMs) targetMs = kMaxTargetMs;
    uint32_t frames = targetMs * (kSampleRate / 1000);
    userMinTargetFrames_.store(frames, std::memory_order_release);
    targetFrames_.store(frames, std::memory_order_release);
}

void AudioEngine::updateAdaptiveTargetFromP99(uint32_t p99Us) {
    if (!autoAdapt_.load(std::memory_order_acquire)) {
        return;
    }
    // Minimum safe target = 1 Oboe callback burst + observed rxIA p99 + 6 ms safety margin
    uint32_t burst = burstFrames_.load(std::memory_order_relaxed);
    uint32_t p99Frames = static_cast<uint32_t>(
        (static_cast<uint64_t>(p99Us) * kSampleRate) / 1000000ULL);
    uint32_t marginFrames = 6 * (kSampleRate / 1000); // 6 ms
    uint32_t desired = burst + p99Frames + marginFrames;

    // In adaptive mode, use a clean 14 ms floor so a stale manual 60 ms setting never traps it
    uint32_t minAllowed = 14 * (kSampleRate / 1000);
    uint32_t maxAllowed = kMaxTargetMs * (kSampleRate / 1000);
    if (desired < minAllowed) desired = minAllowed;
    if (desired > maxAllowed) desired = maxAllowed;

    targetFrames_.store(desired, std::memory_order_release);
}

void AudioEngine::tuneOboeBuffer() {
    std::lock_guard<std::mutex> lock(streamMutex_);
    if (!stream_ || !running_.load(std::memory_order_acquire)) {
        return;
    }
    auto xrunsRes = stream_->getXRunCount();
    if (!xrunsRes) {
        return;
    }
    int32_t xruns = xrunsRes.value();
    if (xruns > lastXRunCount_) {
        lastXRunCount_ = xruns;
        int32_t burst = stream_->getFramesPerBurst();
        int32_t curBuf = stream_->getBufferSizeInFrames();
        int32_t cap = stream_->getBufferCapacityInFrames();
        int32_t maxDyn = burst * 4;
        if (maxDyn > cap) maxDyn = cap;
        if (burst > 0 && curBuf + burst <= maxDyn) {
            auto r = stream_->setBufferSizeInFrames(curBuf + burst);
            if (r) {
                int32_t newBuf = r.value();
                uint32_t bufUs = static_cast<uint32_t>(
                    (static_cast<uint64_t>(newBuf) * 1000000ULL) / kSampleRate);
                outputLatencyUs_.store(bufUs, std::memory_order_relaxed);
                LOGI("Dynamic Oboe buffer tuned up on XRun (%d): buf=%d (%.1f ms)",
                     xruns, newBuf, static_cast<double>(bufUs) / 1000.0);
            }
        }
    }
}

uint32_t AudioEngine::getTargetBufferUs() const {
    uint32_t frames = targetFrames_.load(std::memory_order_acquire);
    return static_cast<uint32_t>((static_cast<uint64_t>(frames) * 1000000ULL) / kSampleRate);
}

uint32_t AudioEngine::getBufferFillUs() const {
    uint32_t frames = ringBuffer_.availableFrames();
    return static_cast<uint32_t>((static_cast<uint64_t>(frames) * 1000000ULL) / kSampleRate);
}

void AudioEngine::consumeMinMaxFillUs(uint32_t& minUs, uint32_t& maxUs) {
    uint32_t minF = minFillFrames_.exchange(0xFFFFFFFFu, std::memory_order_relaxed);
    uint32_t maxF = maxFillFrames_.exchange(0, std::memory_order_relaxed);
    if (minF == 0xFFFFFFFFu) {
        minF = 0;
    }
    minUs = static_cast<uint32_t>((static_cast<uint64_t>(minF) * 1000000ULL) / kSampleRate);
    maxUs = static_cast<uint32_t>((static_cast<uint64_t>(maxF) * 1000000ULL) / kSampleRate);
}

bool AudioEngine::openStreamLocked() {
    if (stream_) {
        stream_->requestStop();
        stream_->close();
        stream_.reset();
    }

    struct StreamAttempt {
        oboe::SharingMode sharing;
        oboe::AudioFormat format;
        const char* label;
    };

    const StreamAttempt attempts[] = {
        {oboe::SharingMode::Exclusive, oboe::AudioFormat::Float, "Exclusive+Float"},
        {oboe::SharingMode::Exclusive, oboe::AudioFormat::I16,   "Exclusive+I16"},
        {oboe::SharingMode::Shared,    oboe::AudioFormat::Float, "Shared+Float"},
        {oboe::SharingMode::Shared,    oboe::AudioFormat::I16,   "Shared+I16"},
    };

    oboe::Result result = oboe::Result::ErrorInternal;
    for (const auto& attempt : attempts) {
        oboe::AudioStreamBuilder builder;
        builder.setDirection(oboe::Direction::Output)
            ->setPerformanceMode(oboe::PerformanceMode::LowLatency)
            ->setSharingMode(attempt.sharing)
            ->setFormat(attempt.format)
            ->setSampleRate(kSampleRate)
            ->setSampleRateConversionQuality(oboe::SampleRateConversionQuality::Medium)
            ->setChannelCount(oboe::ChannelCount::Stereo)
            ->setUsage(oboe::Usage::Media)
            ->setContentType(oboe::ContentType::Music)
            ->setSessionId(oboe::SessionId::None)
            ->setDataCallback(this)
            ->setErrorCallback(this);

        result = builder.openStream(stream_);
        if (result == oboe::Result::OK && stream_) {
            useFloat_.store(stream_->getFormat() == oboe::AudioFormat::Float,
                            std::memory_order_release);

            int32_t framesPerBurst = stream_->getFramesPerBurst();
            if (framesPerBurst > 0) {
                burstFrames_.store(static_cast<uint32_t>(framesPerBurst), std::memory_order_relaxed);
                stream_->setBufferSizeInFrames(framesPerBurst * 2);
                uint32_t bufUs = static_cast<uint32_t>(
                    (static_cast<uint64_t>(framesPerBurst * 2) * 1000000ULL) / kSampleRate);
                outputLatencyUs_.store(bufUs, std::memory_order_relaxed);

                // If auto-adapt is enabled, start right at burst + 12 ms (ignoring stale manual slider)
                if (autoAdapt_.load(std::memory_order_acquire)) {
                    uint32_t minSafe = static_cast<uint32_t>(framesPerBurst) + 12 * (kSampleRate / 1000);
                    uint32_t maxAllowed = kMaxTargetMs * (kSampleRate / 1000);
                    targetFrames_.store((minSafe < maxAllowed) ? minSafe : maxAllowed,
                                        std::memory_order_release);
                }
            }

            auto xr = stream_->getXRunCount();
            lastXRunCount_ = xr ? xr.value() : 0;

            result = stream_->requestStart();
            if (result == oboe::Result::OK) {
                bool isMmap = oboe::OboeExtensions::isMMapUsed(stream_.get());
                bool isExcl = (stream_->getSharingMode() == oboe::SharingMode::Exclusive);
                bool isFlt = (stream_->getFormat() == oboe::AudioFormat::Float);
                uint32_t flags = (isMmap ? 1u : 0u) | (isExcl ? 2u : 0u) | (isFlt ? 4u : 0u);
                oboeFlags_.store(flags, std::memory_order_relaxed);
                LOGI("Opened Oboe stream (%s): api=%d, mmap=%d, sharing=%d, sr=%d, burst=%d, buf=%d",
                     attempt.label,
                     static_cast<int>(stream_->getAudioApi()),
                     isMmap ? 1 : 0,
                     static_cast<int>(stream_->getSharingMode()),
                     stream_->getSampleRate(),
                     framesPerBurst,
                     stream_->getBufferSizeInFrames());
                return true;
            }
            stream_->close();
            stream_.reset();
        }
    }

    LOGE("Failed to open any Oboe stream: %s", oboe::convertToText(result));
    return false;
}

oboe::DataCallbackResult AudioEngine::onAudioReady(
    oboe::AudioStream* /*audioStream*/,
    void* audioData,
    int32_t numFrames) {

    const bool isFloat = useFloat_.load(std::memory_order_relaxed);
    const size_t byteSize = static_cast<size_t>(numFrames) * kChannels *
                            (isFloat ? sizeof(float) : sizeof(int16_t));

    lastCallbackNumFrames_.store(static_cast<uint32_t>(numFrames), std::memory_order_relaxed);

    if (ringBuffer_.consumeClearIfRequested()) {
        isBuffering_ = true;
        hasResampleFrame_ = false;
        fracPos_ = 0.0;
        isBufferingAtomic_.store(true, std::memory_order_relaxed);
    }

    uint32_t avail = ringBuffer_.availableFrames();
    lastFillFrames_.store(avail, std::memory_order_relaxed);

    uint32_t curMin = minFillFrames_.load(std::memory_order_relaxed);
    if (avail < curMin) minFillFrames_.store(avail, std::memory_order_relaxed);
    uint32_t curMax = maxFillFrames_.load(std::memory_order_relaxed);
    if (avail > curMax) maxFillFrames_.store(avail, std::memory_order_relaxed);

    uint32_t target = targetFrames_.load(std::memory_order_acquire);
    uint32_t emergencyMax = target + kEmergencyDropHeadroomFrames;

    // Helper: write short 2 ms fade-out from last sample to silence (click-free PLC)
    auto writeConcealment = [&](void* dst, int32_t frames) {
        if (fadeOutRem_ == 0) {
            std::memset(dst, 0, byteSize);
            return;
        }
        if (isFloat) {
            auto* out = static_cast<float*>(dst);
            constexpr float kScale = 1.0f / 32768.0f;
            for (int32_t i = 0; i < frames; ++i) {
                if (fadeOutRem_ > 0) {
                    float g = static_cast<float>(fadeOutRem_) / static_cast<float>(kFadeFrames);
                    out[i * 2] = static_cast<float>(lastSampleL_) * kScale * g;
                    out[i * 2 + 1] = static_cast<float>(lastSampleR_) * kScale * g;
                    fadeOutRem_--;
                } else {
                    out[i * 2] = 0.0f;
                    out[i * 2 + 1] = 0.0f;
                }
            }
        } else {
            auto* out = static_cast<int16_t*>(dst);
            for (int32_t i = 0; i < frames; ++i) {
                if (fadeOutRem_ > 0) {
                    int32_t g = static_cast<int32_t>(fadeOutRem_);
                    out[i * 2] = static_cast<int16_t>((static_cast<int32_t>(lastSampleL_) * g) /
                                                      static_cast<int32_t>(kFadeFrames));
                    out[i * 2 + 1] = static_cast<int16_t>((static_cast<int32_t>(lastSampleR_) * g) /
                                                          static_cast<int32_t>(kFadeFrames));
                    fadeOutRem_--;
                } else {
                    out[i * 2] = 0;
                    out[i * 2 + 1] = 0;
                }
            }
        }
        if (fadeOutRem_ == 0) {
            lastSampleL_ = 0;
            lastSampleR_ = 0;
        }
    };

    // Pre-buffering state: wait until ring buffer reaches >= targetFrames
    if (isBuffering_) {
        if (avail < target) {
            writeConcealment(audioData, numFrames);
            return oboe::DataCallbackResult::Continue;
        }
        isBuffering_ = false;
        isBufferingAtomic_.store(false, std::memory_order_relaxed);
        hasResampleFrame_ = false;
        fracPos_ = 0.0;
        fadeInRem_ = kFadeFrames;
        uint32_t resumeUs = static_cast<uint32_t>(
            (static_cast<uint64_t>(avail) * 1000000ULL) / kSampleRate);
        lastResumeFillUs_.store(resumeUs, std::memory_order_relaxed);
    }

    // Emergency hard-drop only if buffer exceeds target + 40 ms (catastrophic burst)
    if (avail > emergencyMax) {
        uint32_t excess = avail - target;
        ringBuffer_.skipFrames(excess);
        drops_.fetch_add(1, std::memory_order_relaxed);
        avail = target;
    }

    // Compute smooth rate-matching playback ratio (+/-0.5% to +/-1.0%) to hold fill near target
    // without dropping samples or inserting silence.
    double ratio = 1.0;
    double errFrames = static_cast<double>(avail) - static_cast<double>(target);
    constexpr double kDeadband = 144.0; // +/-3 ms deadband
    if (errFrames > kDeadband) {
        // Too full -> speed up gently (+0.5% up to +1.0%)
        double adj = 0.005 + ((errFrames - kDeadband) / 48000.0) * 0.15;
        if (adj > 0.010) adj = 0.010;
        ratio = 1.0 + adj;
    } else if (errFrames < -kDeadband) {
        // Getting low -> slow down gently (-0.5% down to -1.0%)
        double adj = 0.005 + ((-errFrames - kDeadband) / 48000.0) * 0.15;
        if (adj > 0.010) adj = 0.010;
        ratio = 1.0 - adj;
    }

    // Ensure enough input frames for this callback at `ratio`
    uint32_t neededFrames = static_cast<uint32_t>(std::ceil(numFrames * ratio)) + 2;
    if (avail < neededFrames) {
        fadeOutRem_ = kFadeFrames;
        writeConcealment(audioData, numFrames);
        underruns_.fetch_add(1, std::memory_order_relaxed);
        isBuffering_ = true;
        isBufferingAtomic_.store(true, std::memory_order_relaxed);
        return oboe::DataCallbackResult::Continue;
    }

    // Initialize linear interpolator frames on first active callback
    if (!hasResampleFrame_) {
        int16_t pair[4];
        if (ringBuffer_.readFramesI16(pair, 2) < 2) {
            writeConcealment(audioData, numFrames);
            return oboe::DataCallbackResult::Continue;
        }
        prevL_ = pair[0];
        prevR_ = pair[1];
        currL_ = pair[2];
        currR_ = pair[3];
        fracPos_ = 0.0;
        hasResampleFrame_ = true;
    }

    constexpr float kScale = 1.0f / 32768.0f;
    for (int32_t i = 0; i < numFrames; ++i) {
        while (fracPos_ >= 1.0) {
            prevL_ = currL_;
            prevR_ = currR_;
            int16_t nextFrame[2];
            if (ringBuffer_.readFramesI16(nextFrame, 1) == 1) {
                currL_ = nextFrame[0];
                currR_ = nextFrame[1];
            }
            fracPos_ -= 1.0;
        }

        double a = fracPos_;
        double sL = static_cast<double>(prevL_) * (1.0 - a) + static_cast<double>(currL_) * a;
        double sR = static_cast<double>(prevR_) * (1.0 - a) + static_cast<double>(currR_) * a;

        if (fadeInRem_ > 0) {
            double g = static_cast<double>(kFadeFrames - fadeInRem_) /
                       static_cast<double>(kFadeFrames);
            sL *= g;
            sR *= g;
            fadeInRem_--;
        }

        if (isFloat) {
            auto* out = static_cast<float*>(audioData);
            out[i * 2] = static_cast<float>(sL) * kScale;
            out[i * 2 + 1] = static_cast<float>(sR) * kScale;
        } else {
            auto* out = static_cast<int16_t*>(audioData);
            out[i * 2] = static_cast<int16_t>(sL);
            out[i * 2 + 1] = static_cast<int16_t>(sR);
        }

        lastSampleL_ = static_cast<int16_t>(sL);
        lastSampleR_ = static_cast<int16_t>(sR);
        fracPos_ += ratio;
    }

    return oboe::DataCallbackResult::Continue;
}

void AudioEngine::onErrorAfterClose(oboe::AudioStream* /*audioStream*/, oboe::Result error) {
    if (error == oboe::Result::ErrorDisconnected && running_.load(std::memory_order_acquire)) {
        LOGW("Audio device disconnected; reopening Oboe stream...");
        std::thread([this]() {
            std::lock_guard<std::mutex> lock(streamMutex_);
            if (running_.load(std::memory_order_acquire)) {
                isBuffering_ = true;
                hasResampleFrame_ = false;
                isBufferingAtomic_.store(true, std::memory_order_relaxed);
                openStreamLocked();
            }
        }).detach();
    }
}
