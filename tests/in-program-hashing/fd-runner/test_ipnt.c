/* test_ipnt: runs an sBPF program ELF once in Firedancer's VM (fd_vm, the interpreter the
   validator uses), with one writable account and the given instruction data, serialized as the
   BPF loader does (ABI v1, aligned, no direct mapping).

     test_ipnt --elf <prog.so> --ws <account data> --ix <hex> [--features on|off|multi3-off|all-off]
               [--out <hex vaddr of 32 bytes to print>] [--reps <n>]

   features: on          SIMD-0529 (enable_big_mod_exp_syscall) and SIMD-0645 (enable_sol_multi3) active
             off         SIMD-0529 gate closed, SIMD-0645 active
             multi3-off  SIMD-0529 active, SIMD-0645 gate closed
             all-off     both closed
   Prints the VM error, r0, the units consumed (entry budget minus what is left) and the bytes at
   --out after the run. Firedancer 63597192, untouched except that this file is added to the build. */

#include "fd_vm.h"
#include "fd_vm_private.h"
#include "test_vm_util.h"
#include "../runtime/fd_bank.h"
#include "../runtime/fd_runtime.h"
#include "../log_collector/fd_log_collector.h"
#include "../../ballet/sbpf/fd_sbpf_loader.h"
#include <stdio.h>
#include <stdlib.h>

static uchar *
read_file( char const * path, ulong * sz ) {
  FILE * f = fopen( path, "rb" );
  if( !f ) FD_LOG_ERR(( "open %s", path ));
  fseek( f, 0, SEEK_END ); long n = ftell( f ); fseek( f, 0, SEEK_SET );
  uchar * b = malloc( (ulong)n + 1UL );
  if( fread( b, 1, (ulong)n, f )!=(ulong)n ) FD_LOG_ERR(( "read %s", path ));
  fclose( f );
  *sz = (ulong)n;
  return b;
}

static ulong
unhex( char const * s, uchar * out, ulong max ) {
  ulong n = strlen( s )/2UL;
  if( n>max ) FD_LOG_ERR(( "hex too long" ));
  for( ulong i=0UL; i<n; i++ ) {
    unsigned v; sscanf( s+2UL*i, "%2x", &v ); out[i] = (uchar)v;
  }
  return n;
}

int
main( int     argc,
      char ** argv ) {
  fd_boot( &argc, &argv );
  char const * elf_path = fd_env_strip_cmdline_cstr ( &argc, &argv, "--elf",      NULL, NULL );
  char const * ws_path  = fd_env_strip_cmdline_cstr ( &argc, &argv, "--ws",       NULL, NULL );
  char const * ix_hex   = fd_env_strip_cmdline_cstr ( &argc, &argv, "--ix",       NULL, "" );
  char const * feat     = fd_env_strip_cmdline_cstr ( &argc, &argv, "--features", NULL, "on" );
  char const * out_hex  = fd_env_strip_cmdline_cstr ( &argc, &argv, "--out",      NULL, "0" );
  ulong        reps     = fd_env_strip_cmdline_ulong( &argc, &argv, "--reps",     NULL, 1UL );
  if( !elf_path || !ws_path ) FD_LOG_ERR(( "usage: --elf <so> --ws <bin> --ix <hex>" ));

  ulong bin_sz; uchar * bin = read_file( elf_path, &bin_sz );
  ulong ws_sz = 0UL; uchar * ws = strcmp( ws_path, "-" ) ? read_file( ws_path, &ws_sz ) : NULL;
  static uchar ix[ 4096 ];
  ulong ix_sz = unhex( ix_hex, ix, sizeof(ix) );
  ulong out_vaddr = strtoul( out_hex, NULL, 16 );

  fd_runtime_t * runtime = aligned_alloc( alignof(fd_runtime_t), fd_ulong_align_up( sizeof(fd_runtime_t), alignof(fd_runtime_t) ) );
  FD_TEST( runtime );
  memset( runtime, 0, sizeof(fd_runtime_t) );
  static fd_exec_instr_ctx_t instr_ctx[1];
  static fd_bank_t           bank[1];
  static fd_txn_out_t        txn_out[1];
  static fd_log_collector_t  log_collector[1];
  fd_log_collector_init( log_collector, 0 );
  runtime->log.log_collector = log_collector;
  test_vm_minimal_exec_instr_ctx( instr_ctx, runtime, bank, txn_out );
  if( !strcmp( feat, "on" ) || !strcmp( feat, "multi3-off" ) ) bank->f.features.enable_big_mod_exp_syscall = 0UL;
  if( !strcmp( feat, "on" ) || !strcmp( feat, "off" ) )        bank->f.features.enable_sol_multi3          = 0UL;
  uint syscall_set = fd_vm_syscall_set( bank->f.slot, &bank->f.features, 0 );
  FD_LOG_NOTICE(( "features %s: big_mod_exp %s, multi3 %s", feat,
                  (syscall_set & FD_SBPF_SYSCALL_BIG_MOD_EXP) ? "registered" : "absent",
                  (syscall_set & FD_SBPF_SYSCALL_MULTI3)      ? "registered" : "absent" ));

  fd_sbpf_loader_config_t config = {0};
  config.elf_deploy_checks = 0;
  config.sbpf_min_version  = FD_SBPF_V0;
  config.sbpf_max_version  = FD_SBPF_V3;
  fd_sbpf_elf_info_t info;
  int err = fd_sbpf_elf_peek( &info, bin, bin_sz, &config );
  if( err ) { printf( "result: elf peek failed %d\n", err ); return 0; }
  void * rodata   = aligned_alloc( FD_SBPF_PROG_RODATA_ALIGN, fd_ulong_align_up( info.bin_sz, FD_SBPF_PROG_RODATA_ALIGN ) );
  void * prog_mem = aligned_alloc( fd_sbpf_program_align(), fd_ulong_align_up( fd_sbpf_program_footprint( &info ), fd_sbpf_program_align() ) );
  fd_sbpf_program_t * prog = fd_sbpf_program_new( prog_mem, &info, rodata );
  void * scratch = malloc( bin_sz );
  err = fd_sbpf_program_load( prog, bin, bin_sz, syscall_set, &config, scratch, bin_sz );
  if( err ) { printf( "result: elf load failed %d\n", err ); return 0; }
  printf( "sbpf version %u, text_cnt %u\n", (uint)prog->info.sbpf_version, (uint)prog->info.text_cnt );

  /* serialized input: 1 account, then instruction data, then program id */
  ulong acc_off  = 8UL;
  ulong data_off = acc_off + 88UL;
  ulong after    = fd_ulong_align_up( data_off + ws_sz + 10240UL, 8UL ) + 8UL;
  ulong ix_off   = after + 8UL;
  ulong in_sz    = ix_off + ix_sz + 32UL;
  uchar * in     = aligned_alloc( 16UL, fd_ulong_align_up( in_sz, 16UL ) );

  fd_sha256_t _sha[1]; fd_sha256_t * sha = fd_sha256_join( fd_sha256_new( _sha ) );
  void * vm_mem = aligned_alloc( fd_vm_align(), fd_ulong_align_up( fd_vm_footprint(), fd_vm_align() ) );
  ulong const entry_cu = 1400000UL;
  long best = LONG_MAX;
  for( ulong rep=0UL; rep<reps; rep++ ) {
    memset( in, 0, in_sz );
    FD_STORE( ulong, in, 1UL );
    in[ acc_off+0 ] = 0xff; in[ acc_off+1 ] = 0; in[ acc_off+2 ] = 1; in[ acc_off+3 ] = 0;
    memset( in+acc_off+8, 0x11, 32 );            /* key   */
    memset( in+acc_off+40, 0x22, 32 );           /* owner */
    FD_STORE( ulong, in+acc_off+72, 1000000000UL );
    FD_STORE( ulong, in+acc_off+80, ws_sz );
    if( ws_sz ) memcpy( in+data_off, ws, ws_sz );
    FD_STORE( ulong, in+after, ix_sz );
    memcpy( in+ix_off, ix, ix_sz );
    memset( in+ix_off+ix_sz, 0x33, 32 );        /* program id */

    fd_vm_input_region_t region = {
      .vaddr_offset           = 0UL,
      .haddr                  = (ulong)in,
      .region_sz              = (uint)in_sz,
      .address_space_reserved = in_sz,
      .is_writable            = 1U,
    };
    fd_vm_acc_region_meta_t metas[1] = {0};
    ulong reg[ FD_VM_REG_CNT ] = {0};
    reg[1] = 0x400000000UL;
    reg[2] = 0x400000000UL + ix_off;
    fd_vm_t * vm = fd_vm_join( fd_vm_new( vm_mem ) );
    vm = fd_vm_init( vm, instr_ctx, FD_VM_HEAP_DEFAULT, entry_cu,
                     prog->rodata, prog->rodata_sz, prog->text, prog->info.text_cnt, prog->info.text_off, prog->info.text_sz,
                     prog->entry_pc, (ulong const *)prog->calldests, prog->info.sbpf_version, NULL, sha,
                     &region, 1U, metas, 0, 0, reg );
    FD_TEST( vm );
    err = fd_vm_validate( vm );
    if( err ) { printf( "result: validate failed %d (%s)\n", err, fd_vm_strerror( err ) ); return 0; }
    long dt = -fd_log_wallclock();
    err = fd_vm_exec( vm );
    dt += fd_log_wallclock();
    if( dt<best ) best = dt;
    if( rep==reps-1UL ) {
      printf( "result: err %d (%s), r0 %lu\n", err, fd_vm_strerror( err ), vm->reg[0] );
      printf( "units consumed: %lu\n", entry_cu - vm->cu );
      if( out_vaddr ) {
        printf( "output: " );
        for( ulong i=0UL; i<32UL; i++ ) printf( "%02x", in[ out_vaddr-0x400000000UL+i ] );
        printf( "\n" );
      }
      printf( "best wall time of %lu runs: %ld ns\n", reps, best );
    }
    fd_vm_delete( fd_vm_leave( vm ) );
  }
  fd_halt();
  return 0;
}
