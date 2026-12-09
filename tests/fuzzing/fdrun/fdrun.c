/* Replays records written by `pfuzz emit` through one Firedancer sol_compat library, to run
   that library under a sanitizer. Each record: [u32 len][SyscallContext][u32 len][expected
   effects, as the release build of Firedancer encoded them]. The output must be equal byte
   for byte. Build with clang and -fsanitize=...; the library is loaded with dlopen.
     fdrun <libfd_exec_sol_compat.so> <records> [max] [skip] */
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int (*exec_fn)( unsigned char *, unsigned long *, unsigned char const *, unsigned long );
typedef void (*init_fn)( int );

static unsigned char * rd( FILE * f, uint32_t * len ) {
  if( fread( len, 4, 1, f )!=1 ) return NULL;
  unsigned char * b = malloc( *len ? *len : 1 );
  if( *len && fread( b, 1, *len, f )!=*len ) { free( b ); return NULL; }
  return b;
}

int main( int argc, char ** argv ) {
  if( argc<3 ) { fprintf( stderr, "usage: fdrun lib.so records [max]\n" ); return 2; }
  void * h = dlopen( argv[1], RTLD_NOW|RTLD_LOCAL );
  if( !h ) { fprintf( stderr, "dlopen: %s\n", dlerror() ); return 2; }
  init_fn init = (init_fn)dlsym( h, "sol_compat_init" );
  exec_fn exec = (exec_fn)dlsym( h, "sol_compat_vm_syscall_execute_v1" );
  if( !exec ) { fprintf( stderr, "no sol_compat_vm_syscall_execute_v1\n" ); return 2; }
  if( init ) init( 5 );
  FILE * f = fopen( argv[2], "rb" );
  if( !f ) { perror( "records" ); return 2; }
  unsigned long max = argc>3 ? strtoul( argv[3], NULL, 10 ) : ~0UL;
  unsigned long skip = argc>4 ? strtoul( argv[4], NULL, 10 ) : 0UL;
  for( unsigned long k=0UL; k<2UL*skip; k++ ) { uint32_t len; unsigned char * b = rd( f, &len ); if( !b ) break; free( b ); } /* skip whole records */
  unsigned long n = 0, same = 0, refused = 0, differ = 0;
  unsigned char * out = malloc( 4UL<<20 );
  for(;;) {
    uint32_t il, el;
    unsigned char * in = rd( f, &il );
    if( !in ) break;
    unsigned char * exp = rd( f, &el );
    if( !exp ) { free( in ); break; }
    unsigned long osz = 4UL<<20;
    int ok = exec( out, &osz, in, il );
    n++;
    if( !ok ) { refused++; fprintf( stderr, "record %lu: the library refused the input\n", n ); }
    else if( osz!=el || memcmp( out, exp, el ) ) { differ++; if( differ<=20 ) fprintf( stderr, "record %lu: effects differ\n", n ); }
    else same++;
    free( in ); free( exp );
    if( !(n%1000UL) ) { printf( "progress: %lu records, %lu equal, %lu differ, %lu refused\n", n, same, differ, refused ); fflush( stdout ); }
    if( n>=max ) break;
  }
  printf( "fdrun %s: %lu records, %lu equal, %lu differ, %lu refused\n", argv[1], n, same, differ, refused );
  return ( differ || refused ) ? 1 : 0;
}
