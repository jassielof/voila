#ifndef TYPST_SYNTAX_FFI_H
#define TYPST_SYNTAX_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

const char *typst_syntax_ffi_version(void);

char *typst_syntax_parse(const uint8_t *ptr, size_t len, bool is_code);

void typst_syntax_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif // TYPST_SYNTAX_FFI_H
