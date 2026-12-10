#pragma once

#include <atomic>
#include <cstdint>
#include <thread>

#include "AudioEngine.h"

class NetworkClient {
public:
    enum State : int32_t {
        STATE_DISCONNECTED = 0,
        STATE_CONNECTING = 1,
        STATE_CONNECTED = 2,
    };

    enum Mode : int32_t {
        MODE_ADB_TCP = 0,
        MODE_TETHER_TCP = 1,
        MODE_TETHER_UDP = 2,
    };

    NetworkClient() = default;
    ~NetworkClient();

    void start(int32_t port, int32_t mode = MODE_ADB_TCP);
    void stop();

    int32_t getState() const { return state_.load(std::memory_order_relaxed); }
    uint32_t getBufferFillUs() const { return engine_.getBufferFillUs(); }
    uint32_t getOutputLatencyUs() const { return engine_.getOutputLatencyUs(); }
    uint64_t getUnderruns() const { return engine_.getUnderruns(); }
    uint64_t getDrops() const { return engine_.getDrops(); }

private:
    void workerLoop(int32_t port, int32_t mode);
    void runUdpLoop(int32_t port);
    void runSession(int fd, int32_t port, bool listenMode);
    bool recvExact(int fd, uint8_t* dst, size_t len);
    void sendStatusPacket(int fd);

    AudioEngine engine_;
    std::atomic<bool> stopFlag_{false};
    std::atomic<int32_t> state_{STATE_DISCONNECTED};
    std::atomic<int> activeSocket_{-1};
    std::atomic<int> listenSocket_{-1};
    std::thread worker_;
};
