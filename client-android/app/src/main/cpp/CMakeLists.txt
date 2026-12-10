cmake_minimum_required(VERSION 3.22.1)
project(audioshare_native LANGUAGES CXX)

find_package(oboe REQUIRED CONFIG)

add_library(audioshare_native SHARED
    AudioEngine.cpp
    NetworkClient.cpp
    native-lib.cpp
)

target_compile_options(audioshare_native PRIVATE
    -O3
    -Wall
    -Wextra
)

target_link_libraries(audioshare_native
    oboe::oboe
    log
)

# Ensure Prefab's shared liboboe.so is copied into the CMake output directory
# so AGP packages it into lib/<abi>/liboboe.so inside the APK.
add_custom_command(TARGET audioshare_native POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        $<TARGET_FILE:oboe::oboe>
        $<TARGET_FILE_DIR:audioshare_native>/liboboe.so
    COMMENT "Copying liboboe.so into APK native library output directory"
)
