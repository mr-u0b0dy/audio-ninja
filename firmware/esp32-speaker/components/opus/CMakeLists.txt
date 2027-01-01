# The decoder of libopus 1.4 (BSD 3-Clause), from the copy in crates/iamf-sys, in integer arithmetic.

set(opus "${CMAKE_CURRENT_LIST_DIR}/../../../../crates/iamf-sys/vendor/opus")

# What of these only the encoder needs isn't linked.
file(GLOB sources "${opus}/celt/*.c" "${opus}/silk/*.c")
list(FILTER sources EXCLUDE REGEX "opus_custom_demo\\.c$")
list(APPEND sources "${opus}/src/opus.c" "${opus}/src/opus_decoder.c")

idf_component_register(
  SRCS ${sources}
  INCLUDE_DIRS "${opus}/include"
  PRIV_INCLUDE_DIRS "${opus}/celt" "${opus}/silk" "${opus}/silk/fixed" "${opus}/src")

target_compile_definitions(${COMPONENT_LIB} PRIVATE
  OPUS_BUILD FIXED_POINT=1 DISABLE_FLOAT_API VAR_ARRAYS PACKAGE_VERSION="1.4")
target_compile_options(${COMPONENT_LIB} PRIVATE -O3 -w)
