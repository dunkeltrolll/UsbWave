#pragma once

#include <atomic>
#include <cstdint>
#include <cstring>

/// Lock-free Single-Producer Single-Consumer (SPSC) stereo int16 ring buffer.
/// Zero allocations, zero mutexes, safe for Oboe real-time audio callback.
class SpscRingBuffer {
public:
    static constexpr uint32_t kCapacityFrames = 8192; // Power of 2 (~170 ms at 48 kHz)
    static constexpr uint32_t kCapacityMask = kCapacityFrames - 1;
    static constexpr uint32_t kChannels = 2;

    SpscRingBuffer() = default;

    /// Thread-safe request to flush buffer on the consumer side without violating SPSC ownership.
    void requestClear() {
        clearRequested_.store(true, std::memory_order_release);
    }

    /// Called ONLY by the consumer (audio callback).
    bool consumeClearIfRequested() {
        if (clearRequested_.exchange(false, std::memory_order_acq_rel)) {
            uint32_t w = writeFrame_.load(std::memory_order_acquire);
            readFrame_.store(w, std::memory_order_release);
            return true;
        }
        return false;
    }

    /// Approximate number of readable frames. Safe to call from either thread.
    uint32_t availableFrames() const {
        uint32_t w = writeFrame_.load(std::memory_order_acquire);
        uint32_t r = readFrame_.load(std::memory_order_acquire);
        return w - r;
    }

    /// Called ONLY by the producer (network thread).
    /// Returns number of frames actually written.
    uint32_t writeFrames(const int16_t* src, uint32_t numFrames) {
        uint32_t w = writeFrame_.load(std::memory_order_relaxed);
        uint32_t r = readFrame_.load(std::memory_order_acquire);
        uint32_t freeFrames = kCapacityFrames - (w - r);
        if (freeFrames == 0) {
            return 0;
        }
        uint32_t toWrite = (numFrames < freeFrames) ? numFrames : freeFrames;
        uint32_t idx = w & kCapacityMask;
        uint32_t firstPart = kCapacityFrames - idx;
        if (firstPart > toWrite) {
            firstPart = toWrite;
        }
        uint32_t secondPart = toWrite - firstPart;

        std::memcpy(&data_[idx * kChannels], src, firstPart * kChannels * sizeof(int16_t));
        if (secondPart > 0) {
            std::memcpy(&data_[0], src + firstPart * kChannels,
                        secondPart * kChannels * sizeof(int16_t));
        }

        writeFrame_.store(w + toWrite, std::memory_order_release);
        return toWrite;
    }

    /// Called ONLY by the consumer (audio callback).
    uint32_t readFramesI16(int16_t* dst, uint32_t numFrames) {
        uint32_t r = readFrame_.load(std::memory_order_relaxed);
        uint32_t w = writeFrame_.load(std::memory_order_acquire);
        uint32_t avail = w - r;
        if (avail == 0) {
            return 0;
        }
        uint32_t toRead = (numFrames < avail) ? numFrames : avail;
        uint32_t idx = r & kCapacityMask;
        uint32_t firstPart = kCapacityFrames - idx;
        if (firstPart > toRead) {
            firstPart = toRead;
        }
        uint32_t secondPart = toRead - firstPart;

        std::memcpy(dst, &data_[idx * kChannels], firstPart * kChannels * sizeof(int16_t));
        if (secondPart > 0) {
            std::memcpy(dst + firstPart * kChannels, &data_[0],
                        secondPart * kChannels * sizeof(int16_t));
        }

        readFrame_.store(r + toRead, std::memory_order_release);
        return toRead;
    }

    /// Called ONLY by the consumer (audio callback) when Oboe opened a Float stream.
    uint32_t readFramesFloat(float* dst, uint32_t numFrames) {
        uint32_t r = readFrame_.load(std::memory_order_relaxed);
        uint32_t w = writeFrame_.load(std::memory_order_acquire);
        uint32_t avail = w - r;
        if (avail == 0) {
            return 0;
        }
        uint32_t toRead = (numFrames < avail) ? numFrames : avail;
        uint32_t idx = r & kCapacityMask;
        uint32_t firstPart = kCapacityFrames - idx;
        if (firstPart > toRead) {
            firstPart = toRead;
        }
        uint32_t secondPart = toRead - firstPart;

        constexpr float kScale = 1.0f / 32768.0f;
        const int16_t* p1 = &data_[idx * kChannels];
        uint32_t s1 = firstPart * kChannels;
        for (uint32_t i = 0; i < s1; ++i) {
            dst[i] = static_cast<float>(p1[i]) * kScale;
        }
        if (secondPart > 0) {
            const int16_t* p2 = &data_[0];
            uint32_t s2 = secondPart * kChannels;
            float* dst2 = dst + s1;
            for (uint32_t i = 0; i < s2; ++i) {
                dst2[i] = static_cast<float>(p2[i]) * kScale;
            }
        }

        readFrame_.store(r + toRead, std::memory_order_release);
        return toRead;
    }

    /// Called ONLY by the consumer (audio callback) to drop oldest frames for drift control.
    void skipFrames(uint32_t numFrames) {
        uint32_t r = readFrame_.load(std::memory_order_relaxed);
        uint32_t w = writeFrame_.load(std::memory_order_acquire);
        uint32_t avail = w - r;
        uint32_t toSkip = (numFrames < avail) ? numFrames : avail;
        readFrame_.store(r + toSkip, std::memory_order_release);
    }

private:
    alignas(64) std::atomic<uint32_t> writeFrame_{0};
    alignas(64) std::atomic<uint32_t> readFrame_{0};
    std::atomic<bool> clearRequested_{false};
    int16_t data_[kCapacityFrames * kChannels]{};
};
