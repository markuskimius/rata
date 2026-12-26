# Builds monitor_status, the first program of
# docs/develop/c/getting-started.md, with CMake:
#
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata_rmp
#   cmake --build build
cmake_minimum_required(VERSION 3.16)
project(monitor_status C)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)  # build/compile_commands.json, for clangd

find_package(rata_rmp REQUIRED)
add_executable(monitor_status monitor_status.c)
target_link_libraries(monitor_status PRIVATE rata_rmp::rata_rmp)
