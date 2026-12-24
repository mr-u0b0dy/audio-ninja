# Builds the vendored AOM libiamf decoder, its oar renderer, Opus and libFLAC
# as static libraries for the audio-ninja-iamf-sys crate. build.rs drives this
# through the `cmake` crate; nothing here is installed system-wide.
#
# This file is ours (Apache-2.0). It replaces upstream libiamf's top-level
# CMakeLists.txt so that:
#   - codecs come from vendor/ instead of being downloaded at build time;
#   - AAC (fdk-aac) is never built: its licence is not on our allow-list;
#   - the binaural renderer (C++ obr) is left out;
#   - it works with CMake 3.16+ (upstream needs 3.28), and with MSVC.
cmake_minimum_required(VERSION 3.16)
project(audio_ninja_iamf C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

set(VENDOR_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../vendor")
set(IAMF_DIR "${VENDOR_DIR}/libiamf")
set(OAR_DIR "${IAMF_DIR}/dep_external/src/oar")
set(FLAC_DIR "${VENDOR_DIR}/flac")

if(MSVC)
  # Upstream sources trigger many conversion warnings; they are not ours to fix.
  add_compile_options(/W1 /wd4996)
  add_compile_definitions(_CRT_SECURE_NO_WARNINGS)
else()
  add_compile_options(-w)
endif()

# --- Opus (upstream CMake, static, no programs/tests) ----------------------
set(OPUS_BUILD_SHARED_LIBRARY OFF CACHE BOOL "" FORCE)
set(OPUS_BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(OPUS_BUILD_PROGRAMS OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_PKG_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_CMAKE_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
set(BUILD_TESTING OFF CACHE BOOL "" FORCE)
add_subdirectory("${VENDOR_DIR}/opus" opus EXCLUDE_FROM_ALL)

# libiamf includes "opus/opus.h": expose the headers under an opus/ folder.
set(CODEC_INCLUDE_DIR "${CMAKE_CURRENT_BINARY_DIR}/codec_include")
file(GLOB OPUS_PUBLIC_HEADERS "${VENDOR_DIR}/opus/include/*.h")
file(COPY ${OPUS_PUBLIC_HEADERS} DESTINATION "${CODEC_INCLUDE_DIR}/opus")

# --- libFLAC (decoder side, portable C, no asm/intrinsics) -----------------
set(FLAC_SOURCES
  ${FLAC_DIR}/src/libFLAC/bitmath.c
  ${FLAC_DIR}/src/libFLAC/bitreader.c
  ${FLAC_DIR}/src/libFLAC/cpu.c
  ${FLAC_DIR}/src/libFLAC/crc.c
  ${FLAC_DIR}/src/libFLAC/fixed.c
  ${FLAC_DIR}/src/libFLAC/float.c
  ${FLAC_DIR}/src/libFLAC/format.c
  ${FLAC_DIR}/src/libFLAC/lpc.c
  ${FLAC_DIR}/src/libFLAC/md5.c
  ${FLAC_DIR}/src/libFLAC/memory.c
  ${FLAC_DIR}/src/libFLAC/metadata_object.c
  ${FLAC_DIR}/src/libFLAC/stream_decoder.c
  ${FLAC_DIR}/src/libFLAC/window.c
)
if(WIN32)
  list(APPEND FLAC_SOURCES ${FLAC_DIR}/src/share/win_utf8_io/win_utf8_io.c)
endif()
add_library(FLAC STATIC ${FLAC_SOURCES})
target_include_directories(FLAC
  PRIVATE "${FLAC_DIR}/src/libFLAC/include"
  PUBLIC "${FLAC_DIR}/include")
if(CMAKE_VERSION VERSION_GREATER_EQUAL 3.20)
  if(CMAKE_C_BYTE_ORDER STREQUAL "BIG_ENDIAN")
    set(FLAC_BIG_ENDIAN 1)
  else()
    set(FLAC_BIG_ENDIAN 0)
  endif()
else()
  include(TestBigEndian)
  test_big_endian(FLAC_BIG_ENDIAN)
endif()
target_compile_definitions(FLAC
  PUBLIC FLAC__NO_DLL
  PRIVATE
    PACKAGE_VERSION="1.4.3"
    FLAC__HAS_OGG=0
    FLAC__NO_ASM
    HAVE_STDINT_H=1
    HAVE_INTTYPES_H=1
    HAVE_LROUND=1
    ENABLE_64_BIT_WORDS=0
    WORDS_BIGENDIAN=${FLAC_BIG_ENDIAN})

# --- oar (libiamf's loudspeaker renderer, binaural renderer off) -----------
set(OAR_SOURCES
  ${OAR_DIR}/src/common/cvector.c
  ${OAR_DIR}/src/common/cqueue.c
  ${OAR_DIR}/src/common/clog.c
  ${OAR_DIR}/src/common/carray.c
  ${OAR_DIR}/src/common/cdeque.c
  ${OAR_DIR}/src/common/chashmap.c
  ${OAR_DIR}/src/utility/animation.c
  ${OAR_DIR}/src/renderer/audio_element_renderer.c
  ${OAR_DIR}/src/renderer/audio_elements_renderer.c
  ${OAR_DIR}/src/renderer/audio_renderer_base.c
  ${OAR_DIR}/src/renderer/renderer_library_manager.c
  ${OAR_DIR}/src/renderer/renderer_library_utils.c
  ${OAR_DIR}/src/renderer/ear/arch/arm/matrix_render_arm.c
  ${OAR_DIR}/src/renderer/ear/arch/x86/matrix_render_x86.c
  ${OAR_DIR}/src/renderer/ear/matrix_render.c
  ${OAR_DIR}/src/renderer/ear/h2m_rdr.c
  ${OAR_DIR}/src/renderer/ear/m2m_rdr.c
  ${OAR_DIR}/src/renderer/ear/ear.c
  ${OAR_DIR}/src/renderer/downmix/downmix_renderer.c
  ${OAR_DIR}/src/renderer/downmix/downmix.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/object_based_audio_renderer.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/layout.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/utils.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/numc.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/gain_calculator.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/custom_gain_calculator.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/convex_hull.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/dbap_panner_2d.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/vbap_panner_2d.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/vbap_region.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/gain_calculator/vog.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/block_processor/block_processing_channel.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/block_processor/interpret_object_metadata.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/block_processor/processing_block.c
  ${OAR_DIR}/src/renderer/olr/object_audio_renderer/renderer.c
  ${OAR_DIR}/src/renderer/olr/olr.c
  ${OAR_DIR}/src/limiter/audio_effect_peak_limiter.c
  ${OAR_DIR}/src/limiter/oar_limiter.c
  ${OAR_DIR}/src/oar.c
  ${OAR_DIR}/src/oar_utils.c
)
add_library(oar STATIC ${OAR_SOURCES})
target_include_directories(oar
  PUBLIC "${OAR_DIR}/include"
  PRIVATE
    "${OAR_DIR}/src"
    "${OAR_DIR}/src/common"
    "${OAR_DIR}/src/utility"
    "${OAR_DIR}/src/renderer"
    "${OAR_DIR}/src/renderer/ear"
    "${OAR_DIR}/src/renderer/olr"
    "${OAR_DIR}/src/renderer/olr/object_audio_renderer")
if(NOT MSVC)
  target_link_libraries(oar PUBLIC m)
endif()

# --- libiamf ---------------------------------------------------------------
file(GLOB_RECURSE IAMF_SOURCES CONFIGURE_DEPENDS
  "${IAMF_DIR}/src/*.c"
  "${IAMF_DIR}/dep_external/src/wav/*.c")
add_library(iamf STATIC ${IAMF_SOURCES})
target_include_directories(iamf
  PUBLIC "${IAMF_DIR}/include"
  PRIVATE
    "${CODEC_INCLUDE_DIR}"
    "${IAMF_DIR}/dep_external/include"
    "${OAR_DIR}/include"
    "${OAR_DIR}/src/common"
    "${OAR_DIR}/src/limiter"
    "${IAMF_DIR}/src/iamf_dec"
    "${IAMF_DIR}/src/iamf_dec/codec"
    "${IAMF_DIR}/src/iamf_dec/codec/opus"
    "${IAMF_DIR}/src/iamf_dec/codec/aac"
    "${IAMF_DIR}/src/iamf_dec/codec/flac"
    "${IAMF_DIR}/src/iamf_dec/common"
    "${IAMF_DIR}/src/iamf_dec/obu")
# Opus, FLAC and LPCM. No CONFIG_AAC_CODEC: AAC-LC streams are reported as
# unsupported (see VENDORED.md for why fdk-aac is not built).
target_compile_definitions(iamf PRIVATE CONFIG_OPUS_CODEC CONFIG_FLAC_CODEC)
target_link_libraries(iamf PUBLIC opus FLAC oar)

install(TARGETS iamf oar FLAC opus
  ARCHIVE DESTINATION lib
  PUBLIC_HEADER DESTINATION include)
