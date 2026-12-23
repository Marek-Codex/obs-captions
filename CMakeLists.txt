cmake_minimum_required(VERSION 3.24)
project(obs-captions-suite VERSION 1.1.4 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")

# Explicit paths (seeded by scripts/bootstrap-deps.ps1)
set(OBS_DEPS_DIR "${CMAKE_SOURCE_DIR}/.deps/obs" CACHE PATH "OBS 33 headers and import libs")
set(QT6_DEPS_DIR "${CMAKE_SOURCE_DIR}/.deps/qt6" CACHE PATH "OBS Qt6 6.11.1 directory")
set(RUST_STATIC_LIB "${CMAKE_SOURCE_DIR}/target/x86_64-pc-windows-msvc/release/obs_captions_suite.lib" CACHE FILEPATH "Rust staticlib")

# Force Vulkan SDK discovery so obs-deps never shadows SPIR-V headers or glslc
if(DEFINED ENV{VULKAN_SDK})
    set(VULKAN_SDK_ROOT "$ENV{VULKAN_SDK}")
elseif(EXISTS "C:/VulkanSDK/1.4.370.0")
    set(VULKAN_SDK_ROOT "C:/VulkanSDK/1.4.370.0")
endif()

if(VULKAN_SDK_ROOT)
    set(Vulkan_INCLUDE_DIR "${VULKAN_SDK_ROOT}/Include" CACHE PATH "" FORCE)
    set(Vulkan_LIBRARY "${VULKAN_SDK_ROOT}/Lib/vulkan-1.lib" CACHE FILEPATH "" FORCE)
    set(Vulkan_GLSLC_EXECUTABLE "${VULKAN_SDK_ROOT}/Bin/glslc.exe" CACHE FILEPATH "" FORCE)
    set(GGML_VULKAN ON CACHE BOOL "" FORCE)
else()
    set(GGML_VULKAN OFF CACHE BOOL "" FORCE)
endif()

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(GGML_CUDA OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)

add_subdirectory("${CMAKE_SOURCE_DIR}/deps/whisper.cpp" EXCLUDE_FROM_ALL)

# Qt6 (Core, Gui, Widgets only — zero Qt6Svg!)
list(APPEND CMAKE_PREFIX_PATH "${QT6_DEPS_DIR}")
find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets)
set(CMAKE_AUTOMOC ON)

# Shared native ASR bridge static library (also linked by scripts/test.ps1 for workspace tests)
add_library(asr_bridge STATIC EXCLUDE_FROM_ALL
    csrc/asr_bridge.cpp
)
target_include_directories(asr_bridge PRIVATE
    "${CMAKE_SOURCE_DIR}/include"
    "${CMAKE_SOURCE_DIR}/csrc"
    "${OBS_DEPS_DIR}/include"
)
if(GGML_VULKAN)
    target_compile_definitions(asr_bridge PRIVATE OBS_CAPTIONS_HAS_VULKAN=1)
endif()
if(MSVC)
    target_compile_options(asr_bridge PRIVATE /W3 /permissive- /utf-8 /EHsc)
endif()
target_link_libraries(asr_bridge PUBLIC
    whisper
    parakeet
    ggml
    ggml-base
    ggml-cpu
    "$<$<BOOL:${GGML_VULKAN}>:ggml-vulkan>"
)

add_library(obs-captions-suite MODULE
    ui-suite/CaptionOverlaySource.cpp
    ui-suite/PreviewDock.cpp
    ui-suite/SuiteSettingsDialog.cpp
    ui-suite/module_entry.cpp
)

target_include_directories(obs-captions-suite PRIVATE
    "${CMAKE_SOURCE_DIR}/include"
    "${CMAKE_SOURCE_DIR}/csrc"
    "${CMAKE_SOURCE_DIR}/ui-suite"
    "${OBS_DEPS_DIR}/include"
)

if(GGML_VULKAN)
    target_compile_definitions(obs-captions-suite PRIVATE OBS_CAPTIONS_HAS_VULKAN=1)
endif()

if(MSVC)
    target_compile_options(obs-captions-suite PRIVATE /W3 /permissive- /utf-8 /EHsc)
    target_link_options(obs-captions-suite PRIVATE
        /DELAYLOAD:vulkan-1.dll
        /NODEFAULTLIB:LIBCMT
        /NODEFAULTLIB:LIBCMTD
    )
endif()

target_link_libraries(obs-captions-suite PRIVATE
    "${RUST_STATIC_LIB}"
    asr_bridge
    whisper
    parakeet
    ggml
    ggml-base
    ggml-cpu
    "$<$<BOOL:${GGML_VULKAN}>:ggml-vulkan>"
    "${OBS_DEPS_DIR}/lib/obs.lib"
    "${OBS_DEPS_DIR}/lib/obs-frontend-api.lib"
    Qt6::Core
    Qt6::Gui
    Qt6::Widgets
    delayimp
    ws2_32
    userenv
    bcrypt
    ntdll
    advapi32
    crypt32
    secur32
    ncrypt
    gdi32
    ole32
    shell32
    synchronization
)

set_target_properties(obs-captions-suite PROPERTIES
    OUTPUT_NAME "obs-captions-suite"
    PREFIX ""
)

# ---------------------------------------------------------------------------
# OBS Captions Mini — thin set-and-forget shell reusing 100% of core/engine
# ---------------------------------------------------------------------------
add_library(obs-captions-mini MODULE
    ui-suite/CaptionOverlaySource.cpp
    ui-suite/PreviewDock.cpp
    ui-mini/MiniSettingsDialog.cpp
    ui-mini/module_entry.cpp
)

target_include_directories(obs-captions-mini PRIVATE
    "${CMAKE_SOURCE_DIR}/include"
    "${CMAKE_SOURCE_DIR}/csrc"
    "${CMAKE_SOURCE_DIR}/ui-suite"
    "${CMAKE_SOURCE_DIR}/ui-mini"
    "${OBS_DEPS_DIR}/include"
)

target_compile_definitions(obs-captions-mini PRIVATE
    CAPTIONS_MINI_BUILD=1
    "$<$<BOOL:${GGML_VULKAN}>:OBS_CAPTIONS_HAS_VULKAN=1>"
)

if(MSVC)
    target_compile_options(obs-captions-mini PRIVATE /W3 /permissive- /utf-8 /EHsc)
    target_link_options(obs-captions-mini PRIVATE
        /DELAYLOAD:vulkan-1.dll
        /NODEFAULTLIB:LIBCMT
        /NODEFAULTLIB:LIBCMTD
    )
endif()

target_link_libraries(obs-captions-mini PRIVATE
    "${RUST_STATIC_LIB}"
    asr_bridge
    whisper
    parakeet
    ggml
    ggml-base
    ggml-cpu
    "$<$<BOOL:${GGML_VULKAN}>:ggml-vulkan>"
    "${OBS_DEPS_DIR}/lib/obs.lib"
    "${OBS_DEPS_DIR}/lib/obs-frontend-api.lib"
    Qt6::Core
    Qt6::Gui
    Qt6::Widgets
    delayimp
    ws2_32
    userenv
    bcrypt
    ntdll
    advapi32
    crypt32
    secur32
    ncrypt
    gdi32
    ole32
    shell32
    synchronization
)

set_target_properties(obs-captions-mini PROPERTIES
    OUTPUT_NAME "obs-captions-mini"
    PREFIX ""
)
