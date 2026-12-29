cmake_minimum_required(VERSION 3.22.1)
project(tun_bridge LANGUAGES C CXX)

add_library(tun_bridge SHARED
    src/main/cpp/native-tun.cpp
)

find_library(log-lib log)

target_link_options(tun_bridge PRIVATE "-Wl,-z,max-page-size=16384")
target_link_libraries(tun_bridge ${log-lib})
