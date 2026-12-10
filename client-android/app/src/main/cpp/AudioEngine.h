#pragma once

#include <atomic>
#include <cstdint>
#include <memory>
#include <mutex>
#include <oboe/Oboe.h>

#include "RingBuffer.h"

class AudioEngine : public oboe::AudioStreamDataCallback,
                    public oboe::AudioStreamErrorCallback {
public:
    static constexpr int32_t kSampleRate = 48000;
    static constexpr int32_t kChannels = 2;

    static constexpr uint32_t kDefaultTargetMs = 20;
    static constexpr uint32_t kMinTargetMs = 6;
    static constexpr uint32_t kMaxTargetMs = 60;
    // Emergency hard-drop ceiling only on extreme bursts (normal drift is absorbed smoothly by +/-1% resampler)
    static constexpr uint32_t kEmergencyDropHeadroomFrames = 1920; // +40 ms

    AudioEngine() = default;
    ~AudioEngine() override;

    bool start();
    void stop();

    void resetBuffer();
    void resetStats();

    void setTargetBufferMs(uint32_t targetMs);
    void setAutoAdaptEnabled(bool enabled) { autoAdapt_.store(enabled, std::memory_order_release); }
    bool isAutoAdaptEnabled() const { return autoAdapt_.load(std::memory_order_acquire); }

    /// Called periodically on the network thread (NOT in audio callback) to:
    /// 1) adapt target buffer from observed rxIA p99 + Oboe framesPerBurst
    /// 2) dynamically tune Oboe bufferSizeInFrames if hardware XRuns occur
    void updateAdaptiveTargetFromP99(uint32_t p99Us);
    void tuneOboeBuffer();

    uint32_t getTargetBufferUs() const;
    uint32_t getBufferFillUs() const;
    uint32_t getOutputLatencyUs() const { return outputLatencyUs_.load(std::memory_order_relaxed); }
    uint32_t getBurstFrames() const { return burstFrames_.load(std::memory_order_relaxed); }
    uint32_t getOboeFlags() const { return oboeFlags_.load(std::memory_order_relaxed); }
    uint64_t getUnderruns() const { return underruns_.load(std::memory_order_relaxed); }
    uint64_t getDrops() const { return drops_.load(std::memory_order_relaxed); }
    void incrementDrops() { drops_.fetch_add(1, std::memory_order_relaxed); }

    bool isCurrentlyBuffering() const { return isBufferingAtomic_.load(std::memory_order_relaxed); }
    uint32_t getLastResumeFillUs() const { return lastResumeFillUs_.load(std::memory_order_relaxed); }
    uint32_t getLastCallbackNumFrames() const { return lastCallbackNumFrames_.load(std::memory_order_relaxed); }
    void consumeMinMaxFillUs(uint32_t& minUs, uint32_t& maxUs);

    SpscRingBuffer& ringBuffer() { return ringBuffer_; }

    oboe::DataCallbackResult onAudioReady(
        oboe::AudioStream* audioStream,
        void* audioData,
        int32_t numFrames) override;

    void onErrorAfterClose(oboe::AudioStream* audioStream, oboe::Result error) override;

private:
    bool openStreamLocked();

    std::mutex streamMutex_;
    std::shared_ptr<oboe::AudioStream> stream_;
    std::atomic<bool> running_{false};
    std::atomic<bool> useFloat_{false};
    std::atomic<bool> autoAdapt_{true};

    SpscRingBuffer ringBuffer_;

    // Audio-callback-only state (smooth +/-0.5-1% rate-matching resampler + 2 ms fade PLC)
    bool isBuffering_{true};
    bool hasResampleFrame_{false};
    double fracPos_{0.0};
    int16_t prevL_{0};
    int16_t prevR_{0};
    int16_t currL_{0};
    int16_t currR_{0};
    int16_t lastSampleL_{0};
    int16_t lastSampleR_{0};
    uint32_t fadeOutRem_{0};
    uint32_t fadeInRem_{0};
    static constexpr uint32_t kFadeFrames = 96; // 2 ms

    // User floor target & active target in frames
    std::atomic<uint32_t> userMinTargetFrames_{kDefaultTargetMs * (kSampleRate / 1000)};
    std::atomic<uint32_t> targetFrames_{kDefaultTargetMs * (kSampleRate / 1000)};

    // Lock-free telemetry counters
    std::atomic<uint32_t> burstFrames_{256};
    std::atomic<uint32_t> oboeFlags_{0}; // bit0=mmap, bit1=exclusive, bit2=float
    std::atomic<uint32_t> lastFillFrames_{0};
    std::atomic<uint32_t> minFillFrames_{0xFFFFFFFFu};
    std::atomic<uint32_t> maxFillFrames_{0};
    std::atomic<uint32_t> lastResumeFillUs_{0};
    std::atomic<uint32_t> lastCallbackNumFrames_{0};
    std::atomic<bool> isBufferingAtomic_{true};
    std::atomic<uint32_t> outputLatencyUs_{8000};
    std::atomic<uint64_t> underruns_{0};
    std::atomic<uint64_t> drops_{0};
    int32_t lastXRunCount_{0};
};
