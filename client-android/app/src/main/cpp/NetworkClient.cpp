#include "NetworkClient.h"

#include <algorithm>
#include <android/log.h>
#include <arpa/inet.h>
#include <array>
#include <cerrno>
#include <chrono>
#include <cstring>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sched.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>
#include <vector>

#define LOG_TAG "AudioShareNet"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, LOG_TAG, __VA_ARGS__)

namespace {
constexpr uint32_t kExpectedSampleRate = 48000;
constexpr uint16_t kExpectedChannels = 2;
constexpr uint16_t kExpectedBitsPerSample = 16;
constexpr size_t kHandshakeBytes = 12;
constexpr size_t kAudioHeaderBytes = 12; // u32 seq + u64 pc_send_us
constexpr size_t kStatusBytes = 84;      // STS4 diagnostic telemetry (includes burst + oboeFlags)
constexpr size_t kMaxPacketBytes = 4096;
constexpr uint16_t kControlPacketSentinel = 0xFFFF;
constexpr uint8_t kControlCmdSetTargetMs = 0x01;
constexpr uint8_t kControlCmdSetAutoAdapt = 0x02;

uint16_t readU16LE(const uint8_t* p) {
    return static_cast<uint16_t>(p[0]) | (static_cast<uint16_t>(p[1]) << 8);
}

uint32_t readU32LE(const uint8_t* p) {
    return static_cast<uint32_t>(p[0]) |
           (static_cast<uint32_t>(p[1]) << 8) |
           (static_cast<uint32_t>(p[2]) << 16) |
           (static_cast<uint32_t>(p[3]) << 24);
}

uint64_t readU64LE(const uint8_t* p) {
    uint64_t v = 0;
    for (int i = 0; i < 8; ++i) {
        v |= (static_cast<uint64_t>(p[i]) << (i * 8));
    }
    return v;
}

void writeU32LE(uint8_t* p, uint32_t v) {
    p[0] = static_cast<uint8_t>(v & 0xFF);
    p[1] = static_cast<uint8_t>((v >> 8) & 0xFF);
    p[2] = static_cast<uint8_t>((v >> 16) & 0xFF);
    p[3] = static_cast<uint8_t>((v >> 24) & 0xFF);
}

void writeU64LE(uint8_t* p, uint64_t v) {
    for (int i = 0; i < 8; ++i) {
        p[i] = static_cast<uint8_t>((v >> (i * 8)) & 0xFF);
    }
}

struct InterArrivalTracker {
    static constexpr size_t kWindowSize = 2000;
    std::array<uint32_t, kWindowSize> ring{};
    size_t count = 0;
    size_t cursor = 0;
    uint32_t maxUs = 0;
    std::array<uint32_t, 5> hist{}; // <7ms, 7-15, 15-30, 30-60, >60ms
    uint64_t seqLost = 0;
    uint64_t seqOoo = 0;

    void reset() {
        count = 0;
        cursor = 0;
        maxUs = 0;
        hist.fill(0);
        seqLost = 0;
        seqOoo = 0;
    }

    void record(uint32_t deltaUs) {
        if (deltaUs > maxUs) maxUs = deltaUs;
        ring[cursor] = deltaUs;
        cursor = (cursor + 1) % kWindowSize;
        if (count < kWindowSize) count++;

        if (deltaUs < 7000) {
            hist[0]++;
        } else if (deltaUs < 15000) {
            hist[1]++;
        } else if (deltaUs < 30000) {
            hist[2]++;
        } else if (deltaUs < 60000) {
            hist[3]++;
        } else {
            hist[4]++;
        }
    }

    uint32_t computeP99Us() const {
        if (count == 0) return 0;
        std::vector<uint32_t> tmp(ring.begin(), ring.begin() + static_cast<ptrdiff_t>(count));
        size_t idx = (count * 99) / 100;
        if (idx >= count) idx = count - 1;
        std::nth_element(tmp.begin(), tmp.begin() + static_cast<ptrdiff_t>(idx), tmp.end());
        return tmp[idx];
    }
};

void elevateNetworkThreadPriority() {
    struct sched_param sp{};
    sp.sched_priority = 1;
    if (::sched_setscheduler(0, SCHED_FIFO, &sp) == 0) {
        LOGI("Network thread priority elevated: SCHED_FIFO prio=1");
        return;
    }
    if (::setpriority(PRIO_PROCESS, 0, -19) == 0) {
        LOGI("Network thread priority elevated: nice=%d", ::getpriority(PRIO_PROCESS, 0));
    } else {
        LOGW("Failed to set nice -19 (errno=%d); current nice=%d",
             errno, ::getpriority(PRIO_PROCESS, 0));
    }
}
} // namespace

NetworkClient::~NetworkClient() {
    stop();
}

void NetworkClient::start(int32_t port, int32_t mode) {
    stop();
    stopFlag_.store(false, std::memory_order_release);
    state_.store(STATE_CONNECTING, std::memory_order_release);
    worker_ = std::thread(&NetworkClient::workerLoop, this, port, mode);
}

void NetworkClient::stop() {
    stopFlag_.store(true, std::memory_order_release);
    int lfd = listenSocket_.exchange(-1, std::memory_order_acq_rel);
    if (lfd >= 0) {
        ::shutdown(lfd, SHUT_RDWR);
        ::close(lfd);
    }
    int fd = activeSocket_.exchange(-1, std::memory_order_acq_rel);
    if (fd >= 0) {
        ::shutdown(fd, SHUT_RDWR);
        ::close(fd);
    }
    if (worker_.joinable()) {
        worker_.join();
    }
    engine_.stop();
    state_.store(STATE_DISCONNECTED, std::memory_order_release);
}

bool NetworkClient::recvExact(int fd, uint8_t* dst, size_t len) {
    size_t received = 0;
    while (received < len && !stopFlag_.load(std::memory_order_relaxed)) {
        ssize_t n = ::recv(fd, dst + received, len - received, 0);
        if (n > 0) {
            received += static_cast<size_t>(n);
        } else if (n == 0) {
            return false; // Peer closed connection
        } else {
            if (errno == EINTR) {
                continue;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                continue;
            }
            return false;
        }
    }
    return received == len;
}

void NetworkClient::sendStatusPacket(int fd) {
    // Unused legacy overload kept for header compatibility
    (void)fd;
}

void NetworkClient::workerLoop(int32_t port, int32_t mode) {
    elevateNetworkThreadPriority();

    if (mode == MODE_TETHER_UDP) {
        runUdpLoop(port);
        return;
    }

    const bool listenMode = (mode == MODE_TETHER_TCP);
    if (listenMode) {
        // USB Tethering (RNDIS) mode: listen on 0.0.0.0:port and accept direct TCP from PC
        int lfd = ::socket(AF_INET, SOCK_STREAM, 0);
        if (lfd < 0) {
            state_.store(STATE_DISCONNECTED, std::memory_order_release);
            return;
        }
        int reuse = 1;
        ::setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &reuse, sizeof(reuse));
        struct timeval acceptTv{};
        acceptTv.tv_sec = 0;
        acceptTv.tv_usec = 500000;
        ::setsockopt(lfd, SOL_SOCKET, SO_RCVTIMEO, &acceptTv, sizeof(acceptTv));

        struct sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_port = htons(static_cast<uint16_t>(port));
        addr.sin_addr.s_addr = htonl(INADDR_ANY);

        if (::bind(lfd, reinterpret_cast<struct sockaddr*>(&addr), sizeof(addr)) != 0 ||
            ::listen(lfd, 2) != 0) {
            LOGW("USB Tethering listen failed on port %d (errno=%d)", port, errno);
            ::close(lfd);
            state_.store(STATE_DISCONNECTED, std::memory_order_release);
            return;
        }
        listenSocket_.store(lfd, std::memory_order_release);
        LOGI("USB Tethering mode: listening on 0.0.0.0:%d for direct PC connection", port);

        while (!stopFlag_.load(std::memory_order_relaxed)) {
            state_.store(STATE_CONNECTING, std::memory_order_release);
            int fd = ::accept(lfd, nullptr, nullptr);
            if (fd < 0) {
                if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) {
                    continue;
                }
                if (stopFlag_.load(std::memory_order_relaxed)) {
                    break;
                }
                std::this_thread::sleep_for(std::chrono::milliseconds(200));
                continue;
            }

            int flag = 1;
            ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &flag, sizeof(flag));
            int rcvBuf = 256 * 1024;
            ::setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &rcvBuf, sizeof(rcvBuf));
            struct timeval tv{};
            tv.tv_sec = 1;
            tv.tv_usec = 0;
            ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
            ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

            activeSocket_.store(fd, std::memory_order_release);
            runSession(fd, port, true);
            int expected = fd;
            if (activeSocket_.compare_exchange_strong(expected, -1)) {
                ::close(fd);
            }
        }

        int expectedLfd = lfd;
        if (listenSocket_.compare_exchange_strong(expectedLfd, -1)) {
            ::close(lfd);
        }
        engine_.stop();
        state_.store(STATE_DISCONNECTED, std::memory_order_release);
        return;
    }

    // ADB Reverse mode: connect outbound to 127.0.0.1:port
    while (!stopFlag_.load(std::memory_order_relaxed)) {
        state_.store(STATE_CONNECTING, std::memory_order_release);

        int fd = ::socket(AF_INET, SOCK_STREAM, 0);
        if (fd < 0) {
            std::this_thread::sleep_for(std::chrono::milliseconds(500));
            continue;
        }

        // Low-latency TCP tuning: disable Nagle, large receive buffer (256 KB) to avoid kernel stalls
        int flag = 1;
        ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &flag, sizeof(flag));
        int rcvBuf = 256 * 1024;
        ::setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &rcvBuf, sizeof(rcvBuf));

        // 1 s timeout so blocking recv can check stopFlag cleanly during silence
        struct timeval tv{};
        tv.tv_sec = 1;
        tv.tv_usec = 0;
        ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

        struct sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_port = htons(static_cast<uint16_t>(port));
        addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);

        activeSocket_.store(fd, std::memory_order_release);

        if (::connect(fd, reinterpret_cast<struct sockaddr*>(&addr), sizeof(addr)) != 0) {
            int expected = fd;
            if (activeSocket_.compare_exchange_strong(expected, -1)) {
                ::close(fd);
            }
            for (int i = 0; i < 10 && !stopFlag_.load(std::memory_order_relaxed); ++i) {
                std::this_thread::sleep_for(std::chrono::milliseconds(50));
            }
            continue;
        }

        runSession(fd, port, false);

        int expected = fd;
        if (activeSocket_.compare_exchange_strong(expected, -1)) {
            ::close(fd);
        }
        state_.store(STATE_CONNECTING, std::memory_order_release);
        for (int i = 0; i < 10 && !stopFlag_.load(std::memory_order_relaxed); ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(50));
        }
    }

    engine_.stop();
    state_.store(STATE_DISCONNECTED, std::memory_order_release);
}

void NetworkClient::runUdpLoop(int32_t port) {
    int fd = ::socket(AF_INET, SOCK_DGRAM, 0);
    if (fd < 0) {
        state_.store(STATE_DISCONNECTED, std::memory_order_release);
        return;
    }

    int reuse = 1;
    ::setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &reuse, sizeof(reuse));
    int rcvBuf = 256 * 1024;
    ::setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &rcvBuf, sizeof(rcvBuf));
    struct timeval tv{};
    tv.tv_sec = 0;
    tv.tv_usec = 500000;
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));

    struct sockaddr_in bindAddr{};
    bindAddr.sin_family = AF_INET;
    bindAddr.sin_port = htons(static_cast<uint16_t>(port));
    bindAddr.sin_addr.s_addr = htonl(INADDR_ANY);

    if (::bind(fd, reinterpret_cast<struct sockaddr*>(&bindAddr), sizeof(bindAddr)) != 0) {
        LOGW("UDP bind failed on port %d (errno=%d)", port, errno);
        ::close(fd);
        state_.store(STATE_DISCONNECTED, std::memory_order_release);
        return;
    }

    activeSocket_.store(fd, std::memory_order_release);
    LOGI("USB Tethering UDP mode: listening on 0.0.0.0:%d", port);

    uint8_t dgram[2048];
    InterArrivalTracker tracker;
    bool sessionActive = false;
    struct sockaddr_in peerAddr{};
    socklen_t peerLen = sizeof(peerAddr);
    bool hasLastArrival = false;
    std::chrono::steady_clock::time_point lastArrivalTime{};
    auto lastStatusTime = std::chrono::steady_clock::now();
    auto lastLogTime = lastStatusTime;
    auto lastRxTime = lastStatusTime;
    bool hasExpectedSeq = false;
    uint32_t expectedSeq = 0;
    uint64_t packetsInWindow = 0;
    uint64_t lastPcSendUs = 0;
    uint32_t maxPcDeltaUs = 0;
    int16_t lastPcmL = 0;
    int16_t lastPcmR = 0;
    int16_t plcBuf[480]; // up to 240 stereo frames (5 ms)

    auto sendUdpTelemetry = [&]() {
        if (!sessionActive) return;
        uint8_t pkt[kStatusBytes];
        pkt[0] = 'S';
        pkt[1] = 'T';
        pkt[2] = 'S';
        pkt[3] = '4';
        writeU32LE(pkt + 4, engine_.getBufferFillUs());
        writeU32LE(pkt + 8, engine_.getOutputLatencyUs());
        writeU32LE(pkt + 12, engine_.getTargetBufferUs());
        writeU64LE(pkt + 16, engine_.getUnderruns());
        writeU64LE(pkt + 24, engine_.getDrops());
        writeU64LE(pkt + 32, tracker.seqLost);
        writeU64LE(pkt + 40, tracker.seqOoo);
        writeU32LE(pkt + 48, tracker.maxUs);
        writeU32LE(pkt + 52, tracker.computeP99Us());
        for (int i = 0; i < 5; ++i) {
            writeU32LE(pkt + 56 + i * 4, tracker.hist[i]);
        }
        writeU32LE(pkt + 76, engine_.getBurstFrames());
        writeU32LE(pkt + 80, engine_.getOboeFlags());
        ::sendto(fd, pkt, kStatusBytes, MSG_NOSIGNAL,
                 reinterpret_cast<struct sockaddr*>(&peerAddr), peerLen);
    };

    while (!stopFlag_.load(std::memory_order_relaxed)) {
        struct sockaddr_in srcAddr{};
        socklen_t srcLen = sizeof(srcAddr);
        ssize_t n = ::recvfrom(fd, dgram, sizeof(dgram), 0,
                               reinterpret_cast<struct sockaddr*>(&srcAddr), &srcLen);
        auto now = std::chrono::steady_clock::now();

        if (n < 0) {
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
                if (sessionActive &&
                    std::chrono::duration_cast<std::chrono::milliseconds>(now - lastRxTime).count() > 3000) {
                    LOGI("UDP session timed out (FINAL: underruns=%llu drops=%llu seqLost=%llu seqOoo=%llu "
                         "rxIA[max=%.1fms p99=%.1fms hist(<7:%u 7-15:%u 15-30:%u 30-60:%u >60:%u)] pcDeltaMax=%.1fms)",
                         static_cast<unsigned long long>(engine_.getUnderruns()),
                         static_cast<unsigned long long>(engine_.getDrops()),
                         static_cast<unsigned long long>(tracker.seqLost),
                         static_cast<unsigned long long>(tracker.seqOoo),
                         static_cast<double>(tracker.maxUs) / 1000.0,
                         static_cast<double>(tracker.computeP99Us()) / 1000.0,
                         tracker.hist[0], tracker.hist[1], tracker.hist[2],
                         tracker.hist[3], tracker.hist[4],
                         static_cast<double>(maxPcDeltaUs) / 1000.0);
                    sessionActive = false;
                    engine_.resetBuffer();
                    state_.store(STATE_CONNECTING, std::memory_order_release);
                }
                continue;
            }
            break;
        }

        if (n < 4) continue;
        lastRxTime = now;

        // 1. HELLO: "ASH1" (16 bytes: magic4 | sr4 | ch2 | bits2 | targetMs2 | flags2)
        if (n >= 16 && dgram[0] == 'A' && dgram[1] == 'S' && dgram[2] == 'H' && dgram[3] == '1') {
            uint32_t sr = readU32LE(dgram + 4);
            uint16_t ch = readU16LE(dgram + 8);
            uint16_t bits = readU16LE(dgram + 10);
            uint16_t targetMs = readU16LE(dgram + 12);
            uint16_t flags = readU16LE(dgram + 14);
            if (sr == kExpectedSampleRate && ch == kExpectedChannels && bits == kExpectedBitsPerSample) {
                peerAddr = srcAddr;
                peerLen = srcLen;
                if (!sessionActive) {
                    engine_.setTargetBufferMs(targetMs);
                    engine_.setAutoAdaptEnabled((flags & 1) != 0);
                    engine_.resetStats();
                    engine_.resetBuffer();
                    tracker.reset();
                    hasLastArrival = false;
                    hasExpectedSeq = false;
                    packetsInWindow = 0;
                    maxPcDeltaUs = 0;
                    lastStatusTime = now;
                    lastLogTime = now;
                    if (engine_.start()) {
                        // Drain any UDP packets that queued while Oboe was opening (~200-350 ms)
                        // so startup latency never pollutes inter-arrival max or seqLost.
                        uint8_t drainBuf[2048];
                        while (::recvfrom(fd, drainBuf, sizeof(drainBuf), MSG_DONTWAIT, nullptr, nullptr) > 0) {}
                        auto readyNow = std::chrono::steady_clock::now();
                        lastStatusTime = readyNow;
                        lastLogTime = readyNow;
                        lastRxTime = readyNow;
                        sessionActive = true;
                        state_.store(STATE_CONNECTED, std::memory_order_release);
                        LOGI("Connected (USB Tethering UDP) on port %d (target=%ums auto=%d)",
                             port, static_cast<unsigned>(targetMs), (flags & 1));
                    }
                }
                sendUdpTelemetry();
            }
            continue;
        }

        // 2. CONTROL: "ASC1" (8 bytes: magic4 | cmd1 | rsv1 | val2)
        if (n >= 8 && dgram[0] == 'A' && dgram[1] == 'S' && dgram[2] == 'C' && dgram[3] == '1') {
            uint8_t cmd = dgram[4];
            uint16_t val = readU16LE(dgram + 6);
            if (cmd == kControlCmdSetTargetMs) {
                engine_.setTargetBufferMs(val);
                LOGI("UDP Target buffer updated by PC: %u ms", static_cast<unsigned>(val));
                sendUdpTelemetry();
            } else if (cmd == kControlCmdSetAutoAdapt) {
                engine_.setAutoAdaptEnabled(val != 0);
            }
            continue;
        }

        // 3. AUDIO: "ASA1" (16-byte header: magic4 | seq4 | pc_send_us8 | PCM s16le)
        if (sessionActive && n > 16 &&
            dgram[0] == 'A' && dgram[1] == 'S' && dgram[2] == 'A' && dgram[3] == '1') {
            peerAddr = srcAddr;
            peerLen = srcLen;
            uint32_t pcmBytes = static_cast<uint32_t>(n - 16);
            if ((pcmBytes % 4) != 0) continue;
            uint32_t frames = pcmBytes / 4;

            uint32_t seq = readU32LE(dgram + 4);
            uint64_t pcSendUs = readU64LE(dgram + 8);

            if (hasLastArrival) {
                auto deltaUs = static_cast<uint32_t>(
                    std::chrono::duration_cast<std::chrono::microseconds>(now - lastArrivalTime).count());
                tracker.record(deltaUs);
                if (pcSendUs > lastPcSendUs) {
                    uint32_t pcDelta = static_cast<uint32_t>(pcSendUs - lastPcSendUs);
                    if (pcDelta > maxPcDeltaUs) maxPcDeltaUs = pcDelta;
                }
            }
            hasLastArrival = true;
            lastArrivalTime = now;
            lastPcSendUs = pcSendUs;

            if (hasExpectedSeq) {
                int32_t diff = static_cast<int32_t>(seq - expectedSeq);
                if (diff > 0) {
                    tracker.seqLost += static_cast<uint64_t>(diff);
                    // Short-fade PLC concealment for 1-packet loss instead of dry silence
                    if (diff == 1 && frames <= 240) {
                        uint32_t fadeLen = (frames < 96) ? frames : 96;
                        for (uint32_t i = 0; i < frames; ++i) {
                            if (i < fadeLen) {
                                int32_t g = static_cast<int32_t>(fadeLen - i);
                                plcBuf[i * 2] = static_cast<int16_t>((static_cast<int32_t>(lastPcmL) * g) / static_cast<int32_t>(fadeLen));
                                plcBuf[i * 2 + 1] = static_cast<int16_t>((static_cast<int32_t>(lastPcmR) * g) / static_cast<int32_t>(fadeLen));
                            } else {
                                plcBuf[i * 2] = 0;
                                plcBuf[i * 2 + 1] = 0;
                            }
                        }
                        engine_.ringBuffer().writeFrames(plcBuf, frames);
                    }
                    expectedSeq = seq + 1;
                } else if (diff < 0) {
                    tracker.seqOoo++;
                    continue; // Discard late out-of-order UDP packet
                } else {
                    expectedSeq = seq + 1;
                }
            } else {
                hasExpectedSeq = true;
                expectedSeq = seq + 1;
            }

            const auto* pcm = reinterpret_cast<const int16_t*>(dgram + 16);
            if (frames > 0) {
                lastPcmL = pcm[(frames - 1) * 2];
                lastPcmR = pcm[(frames - 1) * 2 + 1];
            }
            uint32_t written = engine_.ringBuffer().writeFrames(pcm, frames);
            if (written < frames) {
                engine_.incrementDrops();
            }
            packetsInWindow++;

            if (std::chrono::duration_cast<std::chrono::milliseconds>(now - lastStatusTime).count() >= 500) {
                engine_.updateAdaptiveTargetFromP99(tracker.computeP99Us());
                engine_.tuneOboeBuffer();
                sendUdpTelemetry();
                lastStatusTime = now;
            }
            auto logElapsedMs = std::chrono::duration_cast<std::chrono::milliseconds>(now - lastLogTime).count();
            if (logElapsedMs >= 10000) {
                double pps = (static_cast<double>(packetsInWindow) * 1000.0) / static_cast<double>(logElapsedMs);
                uint32_t minFillUs = 0, maxFillUs = 0;
                engine_.consumeMinMaxFillUs(minFillUs, maxFillUs);
                LOGI("Diag(UDP): pps=%.1f fill=%.1fms(min=%.1f,max=%.1f,resume=%.1f,buf=%d) target=%.0fms "
                     "underruns=%llu drops=%llu seqLost=%llu seqOoo=%llu "
                     "rxIA[max=%.1fms p99=%.1fms hist(<7:%u 7-15:%u 15-30:%u 30-60:%u >60:%u)] "
                     "pcDeltaMax=%.1fms cbFrames=%u",
                     pps,
                     static_cast<double>(engine_.getBufferFillUs()) / 1000.0,
                     static_cast<double>(minFillUs) / 1000.0,
                     static_cast<double>(maxFillUs) / 1000.0,
                     static_cast<double>(engine_.getLastResumeFillUs()) / 1000.0,
                     engine_.isCurrentlyBuffering() ? 1 : 0,
                     static_cast<double>(engine_.getTargetBufferUs()) / 1000.0,
                     static_cast<unsigned long long>(engine_.getUnderruns()),
                     static_cast<unsigned long long>(engine_.getDrops()),
                     static_cast<unsigned long long>(tracker.seqLost),
                     static_cast<unsigned long long>(tracker.seqOoo),
                     static_cast<double>(tracker.maxUs) / 1000.0,
                     static_cast<double>(tracker.computeP99Us()) / 1000.0,
                     tracker.hist[0], tracker.hist[1], tracker.hist[2],
                     tracker.hist[3], tracker.hist[4],
                     static_cast<double>(maxPcDeltaUs) / 1000.0,
                     engine_.getLastCallbackNumFrames());
                packetsInWindow = 0;
                lastLogTime = now;
            }
        }
    }

    if (sessionActive) {
        LOGI("UDP Stopped (FINAL: underruns=%llu drops=%llu seqLost=%llu seqOoo=%llu "
             "rxIA[max=%.1fms p99=%.1fms hist(<7:%u 7-15:%u 15-30:%u 30-60:%u >60:%u)] pcDeltaMax=%.1fms)",
             static_cast<unsigned long long>(engine_.getUnderruns()),
             static_cast<unsigned long long>(engine_.getDrops()),
             static_cast<unsigned long long>(tracker.seqLost),
             static_cast<unsigned long long>(tracker.seqOoo),
             static_cast<double>(tracker.maxUs) / 1000.0,
             static_cast<double>(tracker.computeP99Us()) / 1000.0,
             tracker.hist[0], tracker.hist[1], tracker.hist[2],
             tracker.hist[3], tracker.hist[4],
             static_cast<double>(maxPcDeltaUs) / 1000.0);
    }

    int expected = fd;
    if (activeSocket_.compare_exchange_strong(expected, -1)) {
        ::close(fd);
    }
    engine_.stop();
    state_.store(STATE_DISCONNECTED, std::memory_order_release);
}

void NetworkClient::runSession(int fd, int32_t port, bool listenMode) {
    uint8_t handshake[kHandshakeBytes];
    uint8_t lenBuf[2];
    uint8_t payload[kMaxPacketBytes];
    InterArrivalTracker tracker;

    auto sendTelemetry = [&](int sock) {
        uint8_t pkt[kStatusBytes];
        pkt[0] = 'S';
        pkt[1] = 'T';
        pkt[2] = 'S';
        pkt[3] = '4';
        writeU32LE(pkt + 4, engine_.getBufferFillUs());
        writeU32LE(pkt + 8, engine_.getOutputLatencyUs());
        writeU32LE(pkt + 12, engine_.getTargetBufferUs());
        writeU64LE(pkt + 16, engine_.getUnderruns());
        writeU64LE(pkt + 24, engine_.getDrops());
        writeU64LE(pkt + 32, tracker.seqLost);
        writeU64LE(pkt + 40, tracker.seqOoo);
        writeU32LE(pkt + 48, tracker.maxUs);
        writeU32LE(pkt + 52, tracker.computeP99Us());
        for (int i = 0; i < 5; ++i) {
            writeU32LE(pkt + 56 + i * 4, tracker.hist[i]);
        }
        writeU32LE(pkt + 76, engine_.getBurstFrames());
        writeU32LE(pkt + 80, engine_.getOboeFlags());
        ::send(sock, pkt, kStatusBytes, MSG_NOSIGNAL);
    };

    // Read & validate 12-byte handshake ("ASL2")
    if (!recvExact(fd, handshake, kHandshakeBytes)) {
        return;
    }

    bool validMagic = (handshake[0] == 'A' && handshake[1] == 'S' &&
                       handshake[2] == 'L' && handshake[3] == '2');
    uint32_t sampleRate = readU32LE(handshake + 4);
    uint16_t channels = readU16LE(handshake + 8);
    uint16_t bits = readU16LE(handshake + 10);

    if (!validMagic || sampleRate != kExpectedSampleRate ||
        channels != kExpectedChannels || bits != kExpectedBitsPerSample) {
        LOGW("Invalid handshake: sr=%u ch=%u bits=%u", sampleRate, channels, bits);
        return;
    }

    LOGI("Connected (%s) on port %d (ASL2 48kHz stereo s16le)",
         listenMode ? "USB Tethering" : "ADB Reverse", port);
    engine_.resetStats();
    engine_.resetBuffer();
    tracker.reset();
    if (!engine_.start()) {
        LOGW("Failed to start Oboe AudioEngine");
        return;
    }

    state_.store(STATE_CONNECTED, std::memory_order_release);
    auto lastStatusTime = std::chrono::steady_clock::now();
    auto lastLogTime = lastStatusTime;
    bool hasLastArrival = false;
    std::chrono::steady_clock::time_point lastArrivalTime{};
    bool hasExpectedSeq = false;
    uint32_t expectedSeq = 0;
    uint64_t packetsInWindow = 0;
    uint64_t lastPcSendUs = 0;
    uint32_t maxPcDeltaUs = 0;

    while (!stopFlag_.load(std::memory_order_relaxed)) {
        if (!recvExact(fd, lenBuf, 2)) {
            break;
        }
        uint16_t pktLen = readU16LE(lenBuf);

        // Control packet: [0xFFFF][u8 cmd][u16 value_le]
        if (pktLen == kControlPacketSentinel) {
            uint8_t ctrl[3];
            if (!recvExact(fd, ctrl, 3)) {
                break;
            }
            uint16_t val = readU16LE(ctrl + 1);
            if (ctrl[0] == kControlCmdSetTargetMs) {
                engine_.setTargetBufferMs(val);
                LOGI("Target buffer updated by PC: %u ms", static_cast<unsigned>(val));
                sendTelemetry(fd);
            } else if (ctrl[0] == kControlCmdSetAutoAdapt) {
                engine_.setAutoAdaptEnabled(val != 0);
                LOGI("Auto-adapt updated by PC: %s", (val != 0) ? "ON" : "OFF");
            }
            continue;
        }

        if (pktLen <= kAudioHeaderBytes || pktLen > kMaxPacketBytes ||
            ((pktLen - kAudioHeaderBytes) % 4) != 0) {
            LOGW("Invalid packet size: %u", pktLen);
            break;
        }
        if (!recvExact(fd, payload, pktLen)) {
            break;
        }

        auto arrivalNow = std::chrono::steady_clock::now();
        uint32_t seq = readU32LE(payload);
        uint64_t pcSendUs = readU64LE(payload + 4);

        if (hasLastArrival) {
            auto deltaUs = static_cast<uint32_t>(
                std::chrono::duration_cast<std::chrono::microseconds>(
                    arrivalNow - lastArrivalTime)
                    .count());
            tracker.record(deltaUs);
            if (pcSendUs > lastPcSendUs) {
                uint32_t pcDelta = static_cast<uint32_t>(pcSendUs - lastPcSendUs);
                if (pcDelta > maxPcDeltaUs) maxPcDeltaUs = pcDelta;
            }
        }
        hasLastArrival = true;
        lastArrivalTime = arrivalNow;
        lastPcSendUs = pcSendUs;

        if (hasExpectedSeq) {
            int32_t diff = static_cast<int32_t>(seq - expectedSeq);
            if (diff > 0) {
                tracker.seqLost += static_cast<uint64_t>(diff);
                expectedSeq = seq + 1;
            } else if (diff < 0) {
                tracker.seqOoo++;
            } else {
                expectedSeq = seq + 1;
            }
        } else {
            hasExpectedSeq = true;
            expectedSeq = seq + 1;
        }

        uint32_t pcmBytes = pktLen - kAudioHeaderBytes;
        uint32_t frames = pcmBytes / 4;
        uint32_t written = engine_.ringBuffer().writeFrames(
            reinterpret_cast<const int16_t*>(payload + kAudioHeaderBytes), frames);
        if (written < frames) {
            engine_.incrementDrops();
        }
        packetsInWindow++;

        if (std::chrono::duration_cast<std::chrono::milliseconds>(arrivalNow - lastStatusTime)
                .count() >= 500) {
            engine_.updateAdaptiveTargetFromP99(tracker.computeP99Us());
            engine_.tuneOboeBuffer();
            sendTelemetry(fd);
            lastStatusTime = arrivalNow;
        }
        auto logElapsedMs = std::chrono::duration_cast<std::chrono::milliseconds>(
                                arrivalNow - lastLogTime)
                                .count();
        if (logElapsedMs >= 10000) {
            double pps = (static_cast<double>(packetsInWindow) * 1000.0) /
                         static_cast<double>(logElapsedMs);
            uint32_t minFillUs = 0, maxFillUs = 0;
            engine_.consumeMinMaxFillUs(minFillUs, maxFillUs);
            LOGI("Diag: pps=%.1f fill=%.1fms(min=%.1f,max=%.1f,resume=%.1f,buf=%d) target=%.0fms "
                 "underruns=%llu drops=%llu seqLost=%llu seqOoo=%llu "
                 "rxIA[max=%.1fms p99=%.1fms hist(<7:%u 7-15:%u 15-30:%u 30-60:%u >60:%u)] "
                 "pcDeltaMax=%.1fms cbFrames=%u",
                 pps,
                 static_cast<double>(engine_.getBufferFillUs()) / 1000.0,
                 static_cast<double>(minFillUs) / 1000.0,
                 static_cast<double>(maxFillUs) / 1000.0,
                 static_cast<double>(engine_.getLastResumeFillUs()) / 1000.0,
                 engine_.isCurrentlyBuffering() ? 1 : 0,
                 static_cast<double>(engine_.getTargetBufferUs()) / 1000.0,
                 static_cast<unsigned long long>(engine_.getUnderruns()),
                 static_cast<unsigned long long>(engine_.getDrops()),
                 static_cast<unsigned long long>(tracker.seqLost),
                 static_cast<unsigned long long>(tracker.seqOoo),
                 static_cast<double>(tracker.maxUs) / 1000.0,
                 static_cast<double>(tracker.computeP99Us()) / 1000.0,
                 tracker.hist[0], tracker.hist[1], tracker.hist[2],
                 tracker.hist[3], tracker.hist[4],
                 static_cast<double>(maxPcDeltaUs) / 1000.0,
                 engine_.getLastCallbackNumFrames());
            packetsInWindow = 0;
            lastLogTime = arrivalNow;
        }
    }

    LOGI("Disconnected (FINAL: underruns=%llu drops=%llu seqLost=%llu seqOoo=%llu "
         "rxIA[max=%.1fms p99=%.1fms hist(<7:%u 7-15:%u 15-30:%u 30-60:%u >60:%u)] pcDeltaMax=%.1fms)",
         static_cast<unsigned long long>(engine_.getUnderruns()),
         static_cast<unsigned long long>(engine_.getDrops()),
         static_cast<unsigned long long>(tracker.seqLost),
         static_cast<unsigned long long>(tracker.seqOoo),
         static_cast<double>(tracker.maxUs) / 1000.0,
         static_cast<double>(tracker.computeP99Us()) / 1000.0,
         tracker.hist[0], tracker.hist[1], tracker.hist[2],
         tracker.hist[3], tracker.hist[4],
         static_cast<double>(maxPcDeltaUs) / 1000.0);

    engine_.resetBuffer();
}
