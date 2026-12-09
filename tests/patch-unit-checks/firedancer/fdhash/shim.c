/* Shim over the PATCHED Firedancer headers. This and the patch are the only C
   of this folder. build.rs compiles these files with the same flags:

     <FD_ROOT_PATCHED>/src/ballet/bn254/fd_poseidon.c                       Firedancer's Poseidon (BN254)
     <FD_ROOT_PATCHED>/src/ballet/bn254/fd_poseidon_bls12_381.c             the file the patch adds (BLS12-381)
     <FD_ROOT_PATCHED>/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c       the syscall, with the gate (cargo feature "syscall")
     shim.c                                                                 this file

   fd_poseidon_{init,append,fini} and fd_poseidon_bls12_381_{append,fini}
   are called from Rust directly. This file only reports things Rust cannot
   know (size and alignment of fd_poseidon_t, which code path the headers
   selected, which CPU features the compiler was allowed to use, the constants
   the compiled code uses), exposes the static field operations of the new
   file for a direct check, and fills the structs the syscall reads.

   build.rs passes -DSHIM_VARIANT=<n>, the tree it found:
     2  this folder's patch
     1  the baseline prototype (fd_poseidon_tmpl.c, fd_poseidon_init_with_params)
     0  the unpatched commit
   Variants 1 and 0 exist only for `fdhash --timing`, to measure the three
   trees with one harness. For them this file defines the missing
   fd_poseidon_bls12_381_ names itself (see the end of the file). */

#include "ballet/bn254/fd_poseidon.h"

#if SHIM_SYSCALL

#include "flamenco/vm/syscall/fd_vm_syscall.h"

/* One call of the tree's fd_vm_syscall_sol_poseidon, on a VM whose only mapped
   region is the heap, in a bank at the given slot whose feature
   enable_poseidon_bls12_381 activates at feature_slot.
   arg:   the five syscall arguments.
   state: in  0 compute units left, 1 register 0
          out 0 compute units left, 1 register 0, 2 error code for the log, 3 its kind
   Returns what the syscall returns. */

int
shim_syscall( ulong const arg  [ 5 ],
              ulong       state[ 4 ],
              uchar *     heap,
              uint        heap_sz,
              ulong       slot,
              ulong       feature_slot ) {
  static fd_vm_t             vm     [1];
  static fd_exec_instr_ctx_t ctx    [1];
  static fd_bank_t           bank   [1];
  static fd_txn_out_t        txn_out[1];
  static fd_runtime_t        runtime[1];
  static fd_log_collector_t  log    [1];

  log->disabled              = 1;
  runtime->log.log_collector = log;

  bank->f.slot                               = slot;
  bank->f.features.enable_poseidon_bls12_381 = feature_slot;

  txn_out->err.exec_err      = 0;
  txn_out->err.exec_err_kind = FD_EXECUTOR_ERR_KIND_NONE;

  ctx->runtime = runtime;
  ctx->txn_out = txn_out;
  ctx->bank    = bank;

  vm->instr_ctx       = ctx;
  vm->cu              = state[0];
  vm->reg[0]          = state[1];
  vm->region_haddr[3] = (ulong)heap;
  vm->region_ld_sz[3] = heap_sz;
  vm->region_st_sz[3] = heap_sz;

  int ret = fd_vm_syscall_sol_poseidon( vm, arg[0], arg[1], arg[2], arg[3], arg[4] );

  state[0] = vm->cu;
  state[1] = vm->reg[0];
  state[2] = (ulong)(long)txn_out->err.exec_err;
  state[3] = (ulong)(long)txn_out->err.exec_err_kind;
  return ret;
}

#endif

#if SHIM_VARIANT==2
/* The field operations of the patch are static, inside
   fd_poseidon_bls12_381.c. To reach them, that file is included here a second
   time. Its public functions get other names in this copy, so the ones
   Rust calls are those of the object compiled from Firedancer's file alone.
   After this include, fd_bn254_scalar_{validate,add,mul,sqr,to_mont,from_mont}
   are the macros of that file: in this file they mean the BLS12-381
   operations, exactly as in the second compilation of fd_poseidon.c. */
#define fd_poseidon_bls12_381_init   shim_copy_bls12_381_init
#define fd_poseidon_bls12_381_append shim_copy_bls12_381_append
#define fd_poseidon_bls12_381_fini   shim_copy_bls12_381_fini
#include "ballet/bn254/fd_poseidon_bls12_381.c"
#undef fd_poseidon_bls12_381_init
#undef fd_poseidon_bls12_381_append
#undef fd_poseidon_bls12_381_fini
#endif

ulong shim_variant( void ) { return SHIM_VARIANT; }

ulong shim_poseidon_footprint( void ) { return sizeof ( fd_poseidon_t ); }
ulong shim_poseidon_align    ( void ) { return alignof( fd_poseidon_t ); }

/* Which code path the headers selected in this compilation.
   bit 0: FD_HAS_X86   bit 1: __BMI2__ defined   bit 2: __ADX__ defined
   bit 3: the #if of fd_uint256_mul.h is true (assembly branch: mulx, adcx, adox)
   bit 4: USE_FIAT_CRYPTO_MUL (fd_bn254_scalar.h)   bit 5: FD_HAS_INT128
   bit 6: FD_HAS_AVX   bit 7: FD_HAS_AVX512 */
ulong shim_path_flags( void ) {
  ulong f = 0UL;
#if FD_HAS_X86
  f |= 1UL;
#endif
#if defined(__BMI2__)
  f |= 2UL;
#endif
#if defined(__ADX__)
  f |= 4UL;
#endif
#if FD_HAS_X86 && defined(__BMI2__) && defined(__ADX__)
  f |= 8UL;
#endif
#if USE_FIAT_CRYPTO_MUL
  f |= 16UL;
#endif
#if FD_HAS_INT128
  f |= 32UL;
#endif
#if FD_HAS_AVX
  f |= 64UL;
#endif
#if FD_HAS_AVX512
  f |= 128UL;
#endif
  return f;
}

/* Which x86 instruction set extensions the compiler was allowed to use for
   this compilation (set by -march). The order is the one of CPU_FEATURES in
   src/main.rs, which refuses to run when the CPU lacks one of them.
   The list holds the extensions a compiler can choose by itself for integer
   and vector code. It is not every extension a -march value turns on:
   instructions that are only reachable through intrinsics or inline
   assembly (rdrand, clzero, sgx and so on) are left out. */
ulong shim_cpu_features( void ) {
  ulong f = 0UL;
#if defined(__SSE3__)
  f |= 1UL<<0;
#endif
#if defined(__SSSE3__)
  f |= 1UL<<1;
#endif
#if defined(__SSE4_1__)
  f |= 1UL<<2;
#endif
#if defined(__SSE4_2__)
  f |= 1UL<<3;
#endif
#if defined(__POPCNT__)
  f |= 1UL<<4;
#endif
#if defined(__AVX__)
  f |= 1UL<<5;
#endif
#if defined(__AVX2__)
  f |= 1UL<<6;
#endif
#if defined(__FMA__)
  f |= 1UL<<7;
#endif
#if defined(__BMI__)
  f |= 1UL<<8;
#endif
#if defined(__BMI2__)
  f |= 1UL<<9;
#endif
#if defined(__ADX__)
  f |= 1UL<<10;
#endif
#if defined(__LZCNT__)
  f |= 1UL<<11;
#endif
#if defined(__MOVBE__)
  f |= 1UL<<12;
#endif
#if defined(__AES__)
  f |= 1UL<<13;
#endif
#if defined(__PCLMUL__)
  f |= 1UL<<14;
#endif
#if defined(__SHA__)
  f |= 1UL<<15;
#endif
#if defined(__AVX512F__)
  f |= 1UL<<16;
#endif
#if defined(__AVX512BW__)
  f |= 1UL<<17;
#endif
#if defined(__AVX512CD__)
  f |= 1UL<<18;
#endif
#if defined(__AVX512DQ__)
  f |= 1UL<<19;
#endif
#if defined(__AVX512VL__)
  f |= 1UL<<20;
#endif
#if defined(__AVX512IFMA__)
  f |= 1UL<<21;
#endif
#if defined(__AVX512VBMI__)
  f |= 1UL<<22;
#endif
#if defined(__GFNI__)
  f |= 1UL<<23;
#endif
#if defined(__VAES__)
  f |= 1UL<<24;
#endif
#if defined(__VPCLMULQDQ__)
  f |= 1UL<<25;
#endif
#if defined(__F16C__)
  f |= 1UL<<26;
#endif
#if defined(__AVX512VNNI__)
  f |= 1UL<<27;
#endif
#if defined(__AVX512BITALG__)
  f |= 1UL<<28;
#endif
#if defined(__AVX512VBMI2__)
  f |= 1UL<<29;
#endif
#if defined(__AVX512VPOPCNTDQ__)
  f |= 1UL<<30;
#endif
#if defined(__AVX512BF16__)
  f |= 1UL<<31;
#endif
#if defined(__SSE4A__)
  f |= 1UL<<32;
#endif
  return f;
}

/* The compiler that compiled this file. */
char const * shim_compiler( void ) {
#if defined(__clang__)
  return "clang " __clang_version__;
#elif defined(__GNUC__)
  return "gcc " __VERSION__;
#else
  return "unknown";
#endif
}

/* One 64-bit word of the constants the compiled code uses.
   0..3 BN254 r, 4 BN254 -1/r. The BLS12-381 ones are checked through the
   field operations below. */
ulong shim_const( ulong i ) {
  if( i< 4UL ) return fd_bn254_const_r->limbs[ i ];
  if( i==4UL ) return fd_bn254_const_r_inv;
  return 0UL;
}

#if SHIM_VARIANT==2

/* The six BLS12-381 field operations of fd_poseidon_bls12_381.c, one call
   each, under the names fd_poseidon.c uses for them (see the include at the
   top). Arguments are 32-byte little-endian integers, aligned by the caller. */

int shim_bls_validate( fd_uint256_t const * a ) {
  return fd_bn254_scalar_validate( a );
}

void shim_bls_add( fd_uint256_t * r, fd_uint256_t const * a, fd_uint256_t const * b ) {
  fd_bn254_scalar_add( r, a, b );
}

void shim_bls_mul( fd_uint256_t * r, fd_uint256_t const * a, fd_uint256_t const * b ) {
  fd_bn254_scalar_mul( r, a, b );
}

void shim_bls_sqr( fd_uint256_t * r, fd_uint256_t const * a ) {
  fd_bn254_scalar_sqr( r, a );
}

void shim_bls_to_mont( fd_uint256_t * r, fd_uint256_t const * a ) {
  fd_bn254_scalar_to_mont( r, a );
}

void shim_bls_from_mont( fd_uint256_t * r, fd_uint256_t const * a ) {
  fd_bn254_scalar_from_mont( r, a );
}

#else

/* Timing-only variants: the field operation check is not run for them. */

int  shim_bls_validate ( fd_uint256_t const * a ) { (void)a; return 0; }
void shim_bls_add      ( fd_uint256_t * r, fd_uint256_t const * a, fd_uint256_t const * b ) { (void)r; (void)a; (void)b; }
void shim_bls_mul      ( fd_uint256_t * r, fd_uint256_t const * a, fd_uint256_t const * b ) { (void)r; (void)a; (void)b; }
void shim_bls_sqr      ( fd_uint256_t * r, fd_uint256_t const * a ) { (void)r; (void)a; }
void shim_bls_to_mont  ( fd_uint256_t * r, fd_uint256_t const * a ) { (void)r; (void)a; }
void shim_bls_from_mont( fd_uint256_t * r, fd_uint256_t const * a ) { (void)r; (void)a; }

/* The three names Rust calls for BLS12-381, for the two other trees. */

#if SHIM_VARIANT==1

/* Baseline prototype: the parameter set is a field of fd_poseidon_t, set by
   fd_poseidon_init_with_params; append and fini are the common ones. */

fd_poseidon_t *
fd_poseidon_bls12_381_init( fd_poseidon_t * pos, int const big_endian ) {
  return fd_poseidon_init_with_params( pos, FD_POSEIDON_PARAMS_BLS12_381_X5, big_endian );
}

fd_poseidon_t *
fd_poseidon_bls12_381_append( fd_poseidon_t * pos, uchar const * data, ulong sz ) {
  return fd_poseidon_append( pos, data, sz );
}

uchar *
fd_poseidon_bls12_381_fini( fd_poseidon_t * pos, uchar hash[ FD_POSEIDON_HASH_SZ ] ) {
  return fd_poseidon_fini( pos, hash );
}

#else

/* Unpatched commit: no BLS12-381. Never called (`fdhash --timing` skips it). */

fd_poseidon_t *
fd_poseidon_bls12_381_init( fd_poseidon_t * pos, int const big_endian ) {
  (void)pos; (void)big_endian; return NULL;
}

fd_poseidon_t *
fd_poseidon_bls12_381_append( fd_poseidon_t * pos, uchar const * data, ulong sz ) {
  (void)pos; (void)data; (void)sz; return NULL;
}

uchar *
fd_poseidon_bls12_381_fini( fd_poseidon_t * pos, uchar hash[ FD_POSEIDON_HASH_SZ ] ) {
  (void)pos; (void)hash; return NULL;
}

#endif

#endif
