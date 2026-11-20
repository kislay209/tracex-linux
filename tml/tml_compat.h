/* Types used by the vendored TraceX Trace Management Library on Linux.
   On Windows `unsigned long` is 32 bits; the library relies on that, so it is mapped to uint32_t. */
#ifndef TML_COMPAT_H
#define TML_COMPAT_H

#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

typedef uint32_t tml_u32;

#endif
