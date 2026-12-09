#!/bin/bash
# Controls: deliberate errors put one at a time into the patched clients. Each one is built,
# its library saved as ~/fuzz/libs/<client>-<name>.so, its diff saved in ~/fuzz/mutants/, and the
# source restored. The fuzzer must then find every one of them by itself (see detect.sh).
# Usage: mutants.sh fd|agave [names...]
set -u
J=${J:-8}
M=~/fuzz/mutants; mkdir -p $M
FD=~/fuzz/src/firedancer; AG=~/fuzz/src/agave; SDK=~/fuzz/src/solana-sdk
SYS=$FD/src/flamenco/vm/syscall/fd_vm_syscall_crypto.c
BLS=$FD/src/ballet/bn254/fd_poseidon_bls12_381.c
PAR=$FD/src/ballet/bn254/fd_poseidon_bls12_381_params.c
ASYS=$AG/syscalls/src/lib.rs
APOS=$SDK/poseidon/src/lib.rs
ATAB=$SDK/poseidon/src/bls12381_x5.rs

mutate() { # name file perl-expression
  local name=$1 f=$2 e=$3
  cp $f $f.orig
  perl -0pi -e "$e" $f
  if cmp -s $f $f.orig; then echo "MUTANT $name: the edit did not apply"; mv $f.orig $f; return 1; fi
  diff -u $f.orig $f | sed "s#$HOME/fuzz/src/##" > $M/$name.diff
}
restore() { local f=$1; mv $f.orig $f; touch $f; }

build_fd() { # name
  (cd $FD && nice make -j$J MACHINE=native BUILDDIR=plain build/plain/lib/libfd_exec_sol_compat.so >/dev/null 2>$M/$1.build.log) \
    && cp $FD/build/plain/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-$1.so && echo "built fd-$1" || { echo "BUILD FAILED fd-$1"; tail -5 $M/$1.build.log; }
}
build_ag() { # name
  (cd $AG/svm-conformance && PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/fuzz/t-agave nice cargo +1.99.1 build -j $J --release -p solana-svm-conformance --lib >/dev/null 2>$M/$1.build.log) \
    && cp ~/fuzz/t-agave/release/libsolana_svm_conformance.so ~/fuzz/libs/agave-$1.so && echo "built agave-$1" || { echo "BUILD FAILED agave-$1"; tail -20 $M/$1.build.log; }
}

fd_one() {
  case $1 in
  digit) # one hex digit of one round constant, width 8 (7 inputs)
    mutate fd-digit $PAR 's/0xb27768567c8ff98b/0xb27768567c8ff98c/' && { build_fd digit; restore $PAR; } ;;
  norange) # no range check: every 256-bit input accepted
    mutate fd-norange $BLS 's/#define fd_bn254_scalar_validate\(s\)    blst_scalar_fr_check\( fd_type_pun_const\( \(s\) \) \)/#define fd_bn254_scalar_validate(s)    1/' && { build_fd norange; restore $BLS; } ;;
  rangeeq) # range check off by one: r itself accepted
    mutate fd-rangeeq $BLS 's/#define fd_bn254_scalar_validate\(s\)    blst_scalar_fr_check\( fd_type_pun_const\( \(s\) \) \)/#define fd_bn254_scalar_validate(s)    ( blst_scalar_fr_check( fd_type_pun_const( (s) ) ) || !memcmp( (s), fd_bls12_381_const_r, 32 ) )/' && { build_fd rangeeq; restore $BLS; } ;;
  price) # one unit more for parameters = 1
    mutate fd-price $SYS 's/(fd_vm_syscall_sol_poseidon\(.*?)FD_VM_CU_UPDATE\( vm, cost \);/$1FD_VM_CU_UPDATE( vm, cost + (params==1UL) );/s' && { build_fd price; restore $SYS; } ;;
  order-len) # step 8 done input by input inside step 7: a wrong length is seen before a later input is mapped
    mutate fd-order-len $SYS 's/(inputs_haddr\[i\] = FD_VM_MEM_SLICE_HADDR_LD\( vm, input_vec_haddr\[i\].addr, FD_VM_ALIGN_RUST_U8, input_vec_haddr\[i\].len \);)/$1\n    if( FD_UNLIKELY( params==1UL && input_vec_haddr[i].len!=32UL ) ) goto soft_error;/' && { build_fd order-len; restore $SYS; } ;;
  order-endian) # endianness checked before parameters
    mutate fd-order-endian $SYS 's/(fd_vm_syscall_sol_poseidon\(.*?ulong     ret = 1UL; \/\* by default return Ok\(1\) == error \*\/\n)/$1  if( FD_UNLIKELY( endianness>1UL ) ) { FD_VM_ERR_FOR_LOG_SYSCALL( vm, FD_VM_SYSCALL_ERR_POSEIDON_INVALID_ENDIANNESS ); return FD_VM_SYSCALL_ERR_POSEIDON_INVALID_ENDIANNESS; }\n/s' && { build_fd order-endian; restore $SYS; } ;;
  order-zero) # zero inputs returns 1 before the output address is checked
    mutate fd-order-zero $SYS 's/(fd_vm_syscall_sol_poseidon\(.*?)(  uchar \* hash_result = FD_VM_HADDR_QUERY_U8_SLICE\( vm, result_addr, 32UL \);)/$1  if( FD_UNLIKELY( !vals_len ) ) goto soft_error;\n$2/s' && { build_fd order-zero; restore $SYS; } ;;
  order-charge) # the charge taken after the output address is checked
    mutate fd-order-charge $SYS 's/(fd_vm_syscall_sol_poseidon\(.*?)  FD_VM_CU_UPDATE\( vm, cost \);\n(.*?)(  uchar \* hash_result = FD_VM_HADDR_QUERY_U8_SLICE\( vm, result_addr, 32UL \);\n)/$1$2$3  FD_VM_CU_UPDATE( vm, cost );\n/s' && { build_fd order-charge; restore $SYS; } ;;
  nogate) # the feature gate missing
    mutate fd-nogate $SYS 's/params!=0UL && \( params!=1UL \|\| !FD_FEATURE_ACTIVE_BANK\( vm->instr_ctx->bank, enable_poseidon_bls12_381 \) \)/params!=0UL \&\& params!=1UL/' && { build_fd nogate; restore $SYS; } ;;
  u32) # parameters compared on 32 bits only
    mutate fd-u32 $SYS 's/params!=0UL && \( params!=1UL \|\| /(uint)params!=0U \&\& ( (uint)params!=1U || /' && { build_fd u32; restore $SYS; } ;;
  write1) # writes the output (zeros) when it returns 1 for a bad input
    mutate fd-write1 $SYS 's/(fd_poseidon_bls12_381_append : fd_poseidon_append \)\( pos, inputs_haddr\[ i \], input_vec_haddr\[i\].len \)==NULL \) \) \{\n)      goto soft_error;/$1      fd_memset( hash_result, 0, 32UL ); goto soft_error;/' && { build_fd write1; restore $SYS; } ;;
  rounds) # partial rounds of width 6 set to 56 instead of 57
    mutate fd-rounds $BLS 's/\(w\)<6UL \? 56UL : 57UL/(w)<=6UL ? 56UL : 57UL/' && { build_fd rounds; restore $BLS; } ;;
  esac
}

ag_one() {
  case $1 in
  digit) # one hex digit of the first round constant of width 8 (7 inputs)
    mutate agave-digit $ATAB 's/0x53ada42ebdbe3750f185d8aed927c2a339b1023dfde196b58aea362b1458208b/0x53ada42fbdbe3750f185d8aed927c2a339b1023dfde196b58aea362b1458208b/' && { build_ag digit; restore $ATAB; } ;;
  norange) # no range check: inputs at or above r are reduced instead of refused
    mutate agave-norange $APOS 's/(        let hasher: &mut dyn PoseidonBytesHasher = match parameters \{)/        \/\/ MUTANT: reduce inputs modulo r instead of refusing them\n        let reduced: Vec<[u8; 32]> = vals.iter().map(|v| { let mut b = [0u8; 32]; if v.len() == 32 { b.copy_from_slice(v); } let le = matches!(endianness, Endianness::LittleEndian); if le { b.reverse(); } let r: [u8; 32] = [0x73,0xed,0xa7,0x53,0x29,0x9d,0x7d,0x48,0x33,0x39,0xd8,0x08,0x09,0xa1,0xd8,0x05,0x53,0xbd,0xa4,0x02,0xff,0xfe,0x5b,0xfe,0xff,0xff,0xff,0xff,0x00,0x00,0x00,0x01]; while b >= r { let mut borrow = 0i32; for i in (0..32).rev() { let d = b[i] as i32 - r[i] as i32 - borrow; b[i] = d.rem_euclid(256) as u8; borrow = (d < 0) as i32; } } if le { b.reverse(); } b }).collect();\n        let reduced_refs: Vec<&[u8]> = reduced.iter().zip(vals.iter()).map(|(r, v)| if v.len() == 32 { &r[..] } else { *v }).collect();\n        let vals: &[&[u8]] = if matches!(parameters, Parameters::Bls12381X5) { &reduced_refs } else { vals };\n$1/' && { build_ag norange; restore $APOS; } ;;
  price) # one unit more for parameters = 1
    mutate agave-price $ASYS 's/invoke_context.consume_checked\(cost.to_owned\(\)\)\?;/invoke_context.consume_checked(cost.to_owned() + u64::from(matches!(parameters, poseidon::Parameters::Bls12381X5)))?;/' && { build_ag price; restore $ASYS; } ;;
  order) # the early check of the output address removed: it is first checked when the hash is written, after steps 7 and 8
    mutate agave-order $ASYS 's/        \{\n            \/\/ Just a check that this will map later.*?\n        \}\n//s' && { build_ag order; restore $ASYS; } ;;
  nogate) # the feature gate missing
    mutate agave-nogate $ASYS 's/        if parameters == 1 && !invoke_context.get_feature_set\(\).enable_poseidon_bls12_381 \{\n            return Err\(poseidon::PoseidonSyscallError::InvalidParameters.into\(\)\);\n        \}\n//' && { build_ag nogate; restore $ASYS; } ;;
  esac
}

what=$1; shift
for n in "$@"; do
  if [ $what = fd ]; then fd_one $n; else ag_one $n; fi
done
# put the tree back to its built state
if [ $what = fd ]; then (cd $FD && nice make -j$J MACHINE=native BUILDDIR=plain build/plain/lib/libfd_exec_sol_compat.so >/dev/null && cmp build/plain/lib/libfd_exec_sol_compat.so ~/fuzz/libs/fd-detail2.so && echo "fd tree restored: same library as fd-detail2"); fi
if [ $what = agave ]; then build_ag restored-check >/dev/null; cmp ~/fuzz/libs/agave-restored-check.so ~/fuzz/libs/agave-detail2.so && echo "agave tree restored: same library as agave-detail2"; fi
