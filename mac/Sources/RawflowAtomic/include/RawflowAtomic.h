// SPDX-License-Identifier: GPL-3.0-or-later
// The frame ring's `gen` read (S14 §2.5 item 9, §6): an acquire load of a u64 that serve stores atomically from
// another process. Swift's `Atomic` cannot overlay a raw address in a shared map, so this one C function does it.
#ifndef RAWFLOW_ATOMIC_H
#define RAWFLOW_ATOMIC_H

#include <stdint.h>

/// An acquire load of the 8-byte-aligned `uint64_t` at `p` (native byte order).
static inline uint64_t rawflow_load_acquire_u64(const void *p) {
    return __atomic_load_n((const uint64_t *)p, __ATOMIC_ACQUIRE);
}

#endif
