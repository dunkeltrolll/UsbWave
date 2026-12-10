#include <android/log.h>
#include <jni.h>
#include <memory>
#include <mutex>
#include <oboe/Oboe.h>
#include <oboe/OboeExtensions.h>

#include "NetworkClient.h"

#define PROBE_TAG "AudioShareProbe"
#define LOGP(...) __android_log_print(ANDROID_LOG_INFO, PROBE_TAG, __VA_ARGS__)

namespace {
std::mutex gClientMutex;
std::unique_ptr<NetworkClient> gClient;

class DummyCallback : public oboe::AudioStreamDataCallback {
public:
    oboe::DataCallbackResult onAudioReady(oboe::AudioStream*, void* data, int32_t frames) override {
        (void)data;
        (void)frames;
        return oboe::DataCallbackResult::Continue;
    }
};
} // namespace

extern "C" {

JNIEXPORT void JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeStart(
    JNIEnv* /*env*/, jobject /*thiz*/, jint port, jint mode) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    if (!gClient) {
        gClient = std::make_unique<NetworkClient>();
    }
    gClient->start(port, mode);
}

JNIEXPORT void JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeProbeOboe(JNIEnv* /*env*/, jobject /*thiz*/) {
    LOGP("=== OBOE MMAP / BURST PROBE START ===");
    LOGP("MMapSupported=%d MMapEnabled=%d",
         oboe::OboeExtensions::isMMapSupported() ? 1 : 0,
         oboe::OboeExtensions::isMMapEnabled() ? 1 : 0);

    struct ProbeCase {
        const char* name;
        oboe::AudioApi api;
        oboe::SharingMode sharing;
        oboe::AudioFormat format;
        int32_t sampleRate;
        oboe::Usage usage;
        oboe::ContentType content;
        oboe::SessionId session;
    };

    const ProbeCase cases[] = {
        {"AAudio Exc I16  48k Media+Music",   oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::I16,   48000, oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Exc Flt  48k Media+Music",   oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::Float, 48000, oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Exc I16  48k Game+Music",    oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::I16,   48000, oboe::Usage::Game,  oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Exc Flt  48k Game+Music",    oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::Float, 48000, oboe::Usage::Game,  oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Exc Flt  0Hz Media(native)", oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::Float, 0,     oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Exc I16  0Hz Media(native)", oboe::AudioApi::AAudio,   oboe::SharingMode::Exclusive, oboe::AudioFormat::I16,   0,     oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Shr Flt  48k Media+Music",   oboe::AudioApi::AAudio,   oboe::SharingMode::Shared,    oboe::AudioFormat::Float, 48000, oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Shr I16  48k Media+Music",   oboe::AudioApi::AAudio,   oboe::SharingMode::Shared,    oboe::AudioFormat::I16,   48000, oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
        {"AAudio Shr Flt  48k Game+None",     oboe::AudioApi::AAudio,   oboe::SharingMode::Shared,    oboe::AudioFormat::Float, 48000, oboe::Usage::Game,  oboe::ContentType::Sonification, oboe::SessionId::None},
        {"OpenSL Shr I16  48k Media",         oboe::AudioApi::OpenSLES, oboe::SharingMode::Shared,    oboe::AudioFormat::I16,   48000, oboe::Usage::Media, oboe::ContentType::Music, oboe::SessionId::None},
    };

    DummyCallback cb;
    for (const auto& c : cases) {
        oboe::AudioStreamBuilder b;
        b.setDirection(oboe::Direction::Output)
            ->setAudioApi(c.api)
            ->setPerformanceMode(oboe::PerformanceMode::LowLatency)
            ->setSharingMode(c.sharing)
            ->setFormat(c.format)
            ->setChannelCount(oboe::ChannelCount::Stereo)
            ->setUsage(c.usage)
            ->setContentType(c.content)
            ->setSessionId(c.session)
            ->setDataCallback(&cb);
        if (c.sampleRate > 0) {
            b.setSampleRate(c.sampleRate);
        }
        std::shared_ptr<oboe::AudioStream> s;
        auto res = b.openStream(s);
        if (res == oboe::Result::OK && s) {
            int32_t burst = s->getFramesPerBurst();
            int32_t sr = s->getSampleRate();
            double burstMs = (sr > 0) ? (1000.0 * burst / sr) : 0.0;
            bool mmap = oboe::OboeExtensions::isMMapUsed(s.get());
            s->setBufferSizeInFrames(burst * 2);
            LOGP("%-34s -> OK api=%d mmap=%d sharing=%d fmt=%d sr=%d burst=%d(%.2fms) buf=%d cap=%d",
                 c.name,
                 static_cast<int>(s->getAudioApi()),
                 mmap ? 1 : 0,
                 static_cast<int>(s->getSharingMode()),
                 static_cast<int>(s->getFormat()),
                 sr, burst, burstMs,
                 s->getBufferSizeInFrames(),
                 s->getBufferCapacityInFrames());
            s->close();
        } else {
            LOGP("%-34s -> FAIL (%s)", c.name, oboe::convertToText(res));
        }
    }
    LOGP("=== OBOE MMAP / BURST PROBE END ===");
}

JNIEXPORT void JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeStop(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    if (gClient) {
        gClient->stop();
    }
}

JNIEXPORT jint JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeGetState(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    return gClient ? gClient->getState() : NetworkClient::STATE_DISCONNECTED;
}

JNIEXPORT jfloat JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeGetBufferFillMs(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    return gClient ? (static_cast<jfloat>(gClient->getBufferFillUs()) / 1000.0f) : 0.0f;
}

JNIEXPORT jfloat JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeGetOutputLatencyMs(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    return gClient ? (static_cast<jfloat>(gClient->getOutputLatencyUs()) / 1000.0f) : 0.0f;
}

JNIEXPORT jlong JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeGetUnderruns(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    return gClient ? static_cast<jlong>(gClient->getUnderruns()) : 0;
}

JNIEXPORT jlong JNICALL
Java_com_audioshare_usb_NativeAudioClient_nativeGetDrops(JNIEnv* /*env*/, jobject /*thiz*/) {
    std::lock_guard<std::mutex> lock(gClientMutex);
    return gClient ? static_cast<jlong>(gClient->getDrops()) : 0;
}

} // extern "C"
