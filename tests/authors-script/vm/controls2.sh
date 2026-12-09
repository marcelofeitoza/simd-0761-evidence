#!/bin/bash
# Second part of the controls (C6, R3, R2 control). generate_params_poseidon.sage has CRLF line ends, so every sed pattern allows \r.
H=~/authors-script; cd $H/ctl; export MAMBA_ROOT_PREFIX=$H/mm; S="$H/bin/micromamba run -n sage sage"
R=0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001
C=$H/hadeshash/code
echo "== C6: the published permutation scripts, run unchanged, against test_vectors.txt (the Output list)"
for i in 255_3 255_5 254_3 254_5; do [ -s perm_$i.log ] || $S $C/poseidonperm_x5_$i.sage > perm_$i.log 2>&1
  o=$(grep -A1 '^Output:$' perm_$i.log | tail -1); e=$(awk -v h="# poseidonperm_x5_$i" '$0==h{f=1} f&&/^Output:$/{getline; print; exit}' $C/test_vectors.txt)
  [ -n "$o" ] && [ "$o" = "$e" ] && echo "poseidonperm_x5_$i: output list equals test_vectors.txt" || echo "poseidonperm_x5_$i: DIFFERENT"; done
echo "== R3: the current script with print lines that count draws and redraws (its output file must stay identical)"
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do mkdir -p count2/$t
  sed -e '/^def create_mds_p/,/^def create_mds_gf2n/{s/^\(        xs = rand_list\[:t\]\r\)$/        print("COUNT matrix draw")\r\n\1/;s/^\(            rand_list = \[F(grain_random_bits(n)) for _ in range(0, 2\*t)\]\r\)$/            print("COUNT duplicate redraw")\r\n\1/;s/^\(            continue\r\)$/            print("COUNT zero-sum redraw")\r\n\1/}' \
      -e '/^def generate_matrix/,/^def print_linear_layer/{s/^\(            mds_matrix = create_mds_p(FIELD_SIZE, NUM_CELLS)\r\)$/            print("COUNT failed-test redraw")\r\n\1/}' \
      $C/generate_params_poseidon.sage > count2/$t/generate_params_poseidon.sage; done
diff $C/generate_params_poseidon.sage count2/2/generate_params_poseidon.sage | tr -d '\r'
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do echo "cd count2/$t && sage generate_params_poseidon.sage 1 0 255 $t 5 128 $R > out.log 2>&1"; done | xargs -P 12 -I{} $H/bin/micromamba run -n sage bash -c '{}'
for t in 2 3 4 5 6 7 8 9 10 11 12 13; do f=count2/$t/poseidon_params_n255_t${t}_alpha5_M128.txt
  echo "t=$t: $(grep -h COUNT count2/$t/out.log | sort | uniq -c | tr -s ' ' | tr '\n' ';') file equal to the unchanged run: $(cmp -s $f $H/gen/$t/poseidon_params_n255_t${t}_alpha5_M128.txt && echo yes || echo NO)"; done
echo "== R2 control: the script's three matrix tests on matrices that must fail (t=3)"
for w in "identity|matrix.identity(F, 3)" "blockdiag|matrix(F, 3, 3, [2,0,0, 0,3,1, 0,1,3])" "lowertri|matrix(F, 3, 3, [1,0,0, 1,1,0, 1,1,1])" "circulant|matrix.circulant(vector(F, [2,1,1]))"; do n=${w%%|*}; m=${w#*|}; mkdir -p weak2/$n
  sed -e "s/^linear_layer = generate_matrix(FIELD, FIELD_SIZE, NUM_CELLS)\r$/linear_layer = $m\r/" $C/generate_params_poseidon.sage > weak2/$n/generate_params_poseidon.sage
  (cd weak2/$n && diff $C/generate_params_poseidon.sage generate_params_poseidon.sage | tr -d '\r'; $S generate_params_poseidon.sage 1 0 255 3 5 128 $R > out.log 2>&1; echo "$n: $(grep -A1 '^Result Algorithm' out.log | grep -v '^Result' | grep -v '^--' | tr '\n' ' ')"); done
