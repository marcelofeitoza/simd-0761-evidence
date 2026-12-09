.globl ws_hash
ws_hash:
  lddw r1, 0x4000003d0
  lddw r2, 0x4000002a3
  call 0x780e4c15 // IN
  lddw r3, 0x4000002a3
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 268], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 276], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 284], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 292], r4
  lddw r1, 0x400000570
  lddw r2, 0x400000443
  call 0x780e4c15 // IN
  lddw r3, 0x400000443
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 268], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 276], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 284], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 292], r4
  lddw r1, 0x4000005e8
  lddw r2, 0x4000005a0
  call 0x780e4c15 // SQ
  lddw r1, 0x400000618
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400000648
  lddw r2, 0x400000170
  call 0x780e4c15 // C
  lddw r1, 0x400000678
  lddw r2, 0x4000005a0
  call 0x780e4c15 // SQ
  lddw r1, 0x4000006a8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000006d8
  lddw r2, 0x4000001f8
  call 0x780e4c15 // C
  lddw r1, 0x400000e30
  lddw r2, 0x4000001d4
  call 0x780e4c15 // zt
  lddw r1, 0x400000ec8
  lddw r2, 0x400000170
  call 0x780e4c15 // R
  lddw r1, 0x400000ef8
  lddw r2, 0x4000007cf
  call 0x780e4c15 // Y
  lddw r3, 0x4000007cf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x4000001d4
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 1398], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 1406], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 1414], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 1422], r4
  lddw r1, 0x400000ff0
  lddw r2, 0x400000f28
  call 0x780e4c15 // SQ
  lddw r1, 0x400001020
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001050
  lddw r2, 0x400000ce0
  call 0x780e4c15 // C
  lddw r1, 0x400001080
  lddw r2, 0x40000091d
  call 0x780e4c15 // Y
  lddw r3, 0x40000091d
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x4000010b0
  lddw r2, 0x400000f28
  call 0x780e4c15 // SQ
  lddw r1, 0x4000010e0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001110
  lddw r2, 0x400000d44
  call 0x780e4c15 // C
  lddw r1, 0x400001140
  lddw r2, 0x4000009e3
  call 0x780e4c15 // Y
  lddw r3, 0x4000009e3
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x4000011b8
  lddw r2, 0x400001170
  call 0x780e4c15 // SQ
  lddw r1, 0x4000011e8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001218
  lddw r2, 0x400000dc8
  call 0x780e4c15 // C
  lddw r1, 0x400001970
  lddw r2, 0x400000da8
  call 0x780e4c15 // zt
  lddw r1, 0x400001a68
  lddw r2, 0x400000ce0
  call 0x780e4c15 // R
  lddw r1, 0x400001a98
  lddw r2, 0x400000d44
  call 0x780e4c15 // zt
  lddw r1, 0x400001b30
  lddw r2, 0x400000ce0
  call 0x780e4c15 // R
  lddw r1, 0x400001b60
  lddw r2, 0x40000145f
  call 0x780e4c15 // Y
  lddw r3, 0x40000145f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x400000d44
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 1686], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 1694], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 1702], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 1710], r4
  lddw r3, 0x400000da8
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 1652], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 1660], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 1668], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 1676], r4
  lddw r1, 0x400001c58
  lddw r2, 0x400001b90
  call 0x780e4c15 // SQ
  lddw r1, 0x400001c88
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001cb8
  lddw r2, 0x400001248
  call 0x780e4c15 // C
  lddw r1, 0x400001ce8
  lddw r2, 0x4000015ad
  call 0x780e4c15 // Y
  lddw r3, 0x4000015ad
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x400001d18
  lddw r2, 0x400001b90
  call 0x780e4c15 // SQ
  lddw r1, 0x400001d48
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001d78
  lddw r2, 0x4000012ac
  call 0x780e4c15 // C
  lddw r1, 0x400001da8
  lddw r2, 0x400001673
  call 0x780e4c15 // Y
  lddw r3, 0x400001673
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x400001e20
  lddw r2, 0x400001dd8
  call 0x780e4c15 // SQ
  lddw r1, 0x400001e50
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400001e80
  lddw r2, 0x400001330
  call 0x780e4c15 // C
  lddw r1, 0x400002768
  lddw r2, 0x400001310
  call 0x780e4c15 // zt
  lddw r1, 0x400002860
  lddw r2, 0x400001248
  call 0x780e4c15 // R
  lddw r1, 0x400002890
  lddw r2, 0x4000012ac
  call 0x780e4c15 // zt
  lddw r1, 0x400002928
  lddw r2, 0x400001248
  call 0x780e4c15 // R
  lddw r1, 0x400002958
  lddw r2, 0x400002257
  call 0x780e4c15 // Y
  lddw r3, 0x400002257
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x4000012ac
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3878], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3886], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3894], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3902], r4
  lddw r3, 0x400001310
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3844], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3852], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3860], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3868], r4
  lddw r1, 0x400002a50
  lddw r2, 0x400002988
  call 0x780e4c15 // SQ
  lddw r1, 0x400002a80
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400002ab0
  lddw r2, 0x400001eb0
  call 0x780e4c15 // C
  lddw r1, 0x400002ae0
  lddw r2, 0x4000023a5
  call 0x780e4c15 // Y
  lddw r3, 0x4000023a5
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x400002b10
  lddw r2, 0x400002988
  call 0x780e4c15 // SQ
  lddw r1, 0x400002b40
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400002b70
  lddw r2, 0x4000020c0
  call 0x780e4c15 // C
  lddw r1, 0x400002ba0
  lddw r2, 0x40000246b
  call 0x780e4c15 // Y
  lddw r3, 0x40000246b
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x400002c18
  lddw r2, 0x400002bd0
  call 0x780e4c15 // SQ
  lddw r1, 0x400002c48
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400002c78
  lddw r2, 0x400002128
  call 0x780e4c15 // C
  lddw r1, 0x400010768
  lddw r2, 0x400001f98
  call 0x780e4c15 // zt
  lddw r1, 0x400010880
  lddw r2, 0x400001fb8
  call 0x780e4c15 // R
  lddw r1, 0x4000108b0
  lddw r2, 0x4000020a0
  call 0x780e4c15 // zt
  lddw r1, 0x4000109c8
  lddw r2, 0x400001fb8
  call 0x780e4c15 // R
  lddw r1, 0x4000109f8
  lddw r2, 0x400002d6f
  call 0x780e4c15 // Y
  lddw r3, 0x400002d6f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r3, 0x40000201c
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3278], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3286], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3294], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3302], r4
  ldxdw r4, [r3 + 32]
  stxdw [r3 + 3310], r4
  ldxdw r4, [r3 + 40]
  stxdw [r3 + 3318], r4
  ldxdw r4, [r3 + 48]
  stxdw [r3 + 3326], r4
  ldxdw r4, [r3 + 56]
  stxdw [r3 + 3334], r4
  lddw r3, 0x40000205e
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3278], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3286], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3294], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3302], r4
  ldxdw r4, [r3 + 32]
  stxdw [r3 + 3310], r4
  ldxdw r4, [r3 + 40]
  stxdw [r3 + 3318], r4
  ldxdw r4, [r3 + 48]
  stxdw [r3 + 3326], r4
  ldxdw r4, [r3 + 56]
  stxdw [r3 + 3334], r4
  lddw r1, 0x400011000
  lddw r2, 0x400002e38
  call 0x780e4c15 // SQ
  lddw r1, 0x400011030
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011060
  lddw r2, 0x400002f40
  call 0x780e4c15 // S
  lddw r1, 0x400011118
  lddw r2, 0x4000030d2
  call 0x780e4c15 // R
  lddw r1, 0x400011148
  lddw r2, 0x400003028
  call 0x780e4c15 // C
  lddw r1, 0x400011178
  lddw r2, 0x400003157
  call 0x780e4c15 // D
  lddw r3, 0x400003157
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000111a8
  lddw r2, 0x400003220
  call 0x780e4c15 // SQ
  lddw r1, 0x4000111d8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011208
  lddw r2, 0x400003328
  call 0x780e4c15 // S
  lddw r1, 0x4000112c0
  lddw r2, 0x4000034ba
  call 0x780e4c15 // R
  lddw r1, 0x4000112f0
  lddw r2, 0x400003410
  call 0x780e4c15 // C
  lddw r1, 0x400011320
  lddw r2, 0x40000353f
  call 0x780e4c15 // D
  lddw r3, 0x40000353f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400011350
  lddw r2, 0x400003608
  call 0x780e4c15 // SQ
  lddw r1, 0x400011380
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000113b0
  lddw r2, 0x400003710
  call 0x780e4c15 // S
  lddw r1, 0x400011468
  lddw r2, 0x4000038a2
  call 0x780e4c15 // R
  lddw r1, 0x400011498
  lddw r2, 0x4000037f8
  call 0x780e4c15 // C
  lddw r1, 0x4000114c8
  lddw r2, 0x400003927
  call 0x780e4c15 // D
  lddw r3, 0x400003927
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000114f8
  lddw r2, 0x4000039f0
  call 0x780e4c15 // SQ
  lddw r1, 0x400011528
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011558
  lddw r2, 0x400003af8
  call 0x780e4c15 // S
  lddw r1, 0x400011610
  lddw r2, 0x400003c8a
  call 0x780e4c15 // R
  lddw r1, 0x400011640
  lddw r2, 0x400003be0
  call 0x780e4c15 // C
  lddw r1, 0x400011670
  lddw r2, 0x400003d0f
  call 0x780e4c15 // D
  lddw r3, 0x400003d0f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000116a0
  lddw r2, 0x400003dd8
  call 0x780e4c15 // SQ
  lddw r1, 0x4000116d0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011700
  lddw r2, 0x400003ee0
  call 0x780e4c15 // S
  lddw r1, 0x4000117b8
  lddw r2, 0x400004072
  call 0x780e4c15 // R
  lddw r1, 0x4000117e8
  lddw r2, 0x400003fc8
  call 0x780e4c15 // C
  lddw r1, 0x400011818
  lddw r2, 0x4000040f7
  call 0x780e4c15 // D
  lddw r3, 0x4000040f7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400011848
  lddw r2, 0x4000041c0
  call 0x780e4c15 // SQ
  lddw r1, 0x400011878
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000118a8
  lddw r2, 0x4000042c8
  call 0x780e4c15 // S
  lddw r1, 0x400011960
  lddw r2, 0x40000445a
  call 0x780e4c15 // R
  lddw r1, 0x400011990
  lddw r2, 0x4000043b0
  call 0x780e4c15 // C
  lddw r1, 0x4000119c0
  lddw r2, 0x4000044df
  call 0x780e4c15 // D
  lddw r3, 0x4000044df
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000119f0
  lddw r2, 0x4000045a8
  call 0x780e4c15 // SQ
  lddw r1, 0x400011a20
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011a50
  lddw r2, 0x4000046b0
  call 0x780e4c15 // S
  lddw r1, 0x400011b08
  lddw r2, 0x400004842
  call 0x780e4c15 // R
  lddw r1, 0x400011b38
  lddw r2, 0x400004798
  call 0x780e4c15 // C
  lddw r1, 0x400011b68
  lddw r2, 0x4000048c7
  call 0x780e4c15 // D
  lddw r3, 0x4000048c7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400011b98
  lddw r2, 0x400004990
  call 0x780e4c15 // SQ
  lddw r1, 0x400011bc8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011bf8
  lddw r2, 0x400004a98
  call 0x780e4c15 // S
  lddw r1, 0x400011cb0
  lddw r2, 0x400004c2a
  call 0x780e4c15 // R
  lddw r1, 0x400011ce0
  lddw r2, 0x400004b80
  call 0x780e4c15 // C
  lddw r1, 0x400011d10
  lddw r2, 0x400004caf
  call 0x780e4c15 // D
  lddw r3, 0x400004caf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400011d40
  lddw r2, 0x400004d78
  call 0x780e4c15 // SQ
  lddw r1, 0x400011d70
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011da0
  lddw r2, 0x400004e80
  call 0x780e4c15 // S
  lddw r1, 0x400011e58
  lddw r2, 0x400005012
  call 0x780e4c15 // R
  lddw r1, 0x400011e88
  lddw r2, 0x400004f68
  call 0x780e4c15 // C
  lddw r1, 0x400011eb8
  lddw r2, 0x400005097
  call 0x780e4c15 // D
  lddw r3, 0x400005097
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400011ee8
  lddw r2, 0x400005160
  call 0x780e4c15 // SQ
  lddw r1, 0x400011f18
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400011f48
  lddw r2, 0x400005268
  call 0x780e4c15 // S
  lddw r1, 0x400012000
  lddw r2, 0x4000053fa
  call 0x780e4c15 // R
  lddw r1, 0x400012030
  lddw r2, 0x400005350
  call 0x780e4c15 // C
  lddw r1, 0x400012060
  lddw r2, 0x40000547f
  call 0x780e4c15 // D
  lddw r3, 0x40000547f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012090
  lddw r2, 0x400005548
  call 0x780e4c15 // SQ
  lddw r1, 0x4000120c0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000120f0
  lddw r2, 0x400005650
  call 0x780e4c15 // S
  lddw r1, 0x4000121a8
  lddw r2, 0x4000057e2
  call 0x780e4c15 // R
  lddw r1, 0x4000121d8
  lddw r2, 0x400005738
  call 0x780e4c15 // C
  lddw r1, 0x400012208
  lddw r2, 0x400005867
  call 0x780e4c15 // D
  lddw r3, 0x400005867
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012238
  lddw r2, 0x400005930
  call 0x780e4c15 // SQ
  lddw r1, 0x400012268
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012298
  lddw r2, 0x400005a38
  call 0x780e4c15 // S
  lddw r1, 0x400012350
  lddw r2, 0x400005bca
  call 0x780e4c15 // R
  lddw r1, 0x400012380
  lddw r2, 0x400005b20
  call 0x780e4c15 // C
  lddw r1, 0x4000123b0
  lddw r2, 0x400005c4f
  call 0x780e4c15 // D
  lddw r3, 0x400005c4f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000123e0
  lddw r2, 0x400005d18
  call 0x780e4c15 // SQ
  lddw r1, 0x400012410
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012440
  lddw r2, 0x400005e20
  call 0x780e4c15 // S
  lddw r1, 0x4000124f8
  lddw r2, 0x400005fb2
  call 0x780e4c15 // R
  lddw r1, 0x400012528
  lddw r2, 0x400005f08
  call 0x780e4c15 // C
  lddw r1, 0x400012558
  lddw r2, 0x400006037
  call 0x780e4c15 // D
  lddw r3, 0x400006037
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012588
  lddw r2, 0x400006100
  call 0x780e4c15 // SQ
  lddw r1, 0x4000125b8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000125e8
  lddw r2, 0x400006208
  call 0x780e4c15 // S
  lddw r1, 0x4000126a0
  lddw r2, 0x40000639a
  call 0x780e4c15 // R
  lddw r1, 0x4000126d0
  lddw r2, 0x4000062f0
  call 0x780e4c15 // C
  lddw r1, 0x400012700
  lddw r2, 0x40000641f
  call 0x780e4c15 // D
  lddw r3, 0x40000641f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012730
  lddw r2, 0x4000064e8
  call 0x780e4c15 // SQ
  lddw r1, 0x400012760
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012790
  lddw r2, 0x4000065f0
  call 0x780e4c15 // S
  lddw r1, 0x400012848
  lddw r2, 0x400006782
  call 0x780e4c15 // R
  lddw r1, 0x400012878
  lddw r2, 0x4000066d8
  call 0x780e4c15 // C
  lddw r1, 0x4000128a8
  lddw r2, 0x400006807
  call 0x780e4c15 // D
  lddw r3, 0x400006807
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000128d8
  lddw r2, 0x4000068d0
  call 0x780e4c15 // SQ
  lddw r1, 0x400012908
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012938
  lddw r2, 0x4000069d8
  call 0x780e4c15 // S
  lddw r1, 0x4000129f0
  lddw r2, 0x400006b6a
  call 0x780e4c15 // R
  lddw r1, 0x400012a20
  lddw r2, 0x400006ac0
  call 0x780e4c15 // C
  lddw r1, 0x400012a50
  lddw r2, 0x400006bef
  call 0x780e4c15 // D
  lddw r3, 0x400006bef
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012a80
  lddw r2, 0x400006cb8
  call 0x780e4c15 // SQ
  lddw r1, 0x400012ab0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012ae0
  lddw r2, 0x400006dc0
  call 0x780e4c15 // S
  lddw r1, 0x400012b98
  lddw r2, 0x400006f52
  call 0x780e4c15 // R
  lddw r1, 0x400012bc8
  lddw r2, 0x400006ea8
  call 0x780e4c15 // C
  lddw r1, 0x400012bf8
  lddw r2, 0x400006fd7
  call 0x780e4c15 // D
  lddw r3, 0x400006fd7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012c28
  lddw r2, 0x4000070a0
  call 0x780e4c15 // SQ
  lddw r1, 0x400012c58
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012c88
  lddw r2, 0x4000071a8
  call 0x780e4c15 // S
  lddw r1, 0x400012d40
  lddw r2, 0x40000733a
  call 0x780e4c15 // R
  lddw r1, 0x400012d70
  lddw r2, 0x400007290
  call 0x780e4c15 // C
  lddw r1, 0x400012da0
  lddw r2, 0x4000073bf
  call 0x780e4c15 // D
  lddw r3, 0x4000073bf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012dd0
  lddw r2, 0x400007488
  call 0x780e4c15 // SQ
  lddw r1, 0x400012e00
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012e30
  lddw r2, 0x400007590
  call 0x780e4c15 // S
  lddw r1, 0x400012ee8
  lddw r2, 0x400007722
  call 0x780e4c15 // R
  lddw r1, 0x400012f18
  lddw r2, 0x400007678
  call 0x780e4c15 // C
  lddw r1, 0x400012f48
  lddw r2, 0x4000077a7
  call 0x780e4c15 // D
  lddw r3, 0x4000077a7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400012f78
  lddw r2, 0x400007870
  call 0x780e4c15 // SQ
  lddw r1, 0x400012fa8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400012fd8
  lddw r2, 0x400007978
  call 0x780e4c15 // S
  lddw r1, 0x400013090
  lddw r2, 0x400007b0a
  call 0x780e4c15 // R
  lddw r1, 0x4000130c0
  lddw r2, 0x400007a60
  call 0x780e4c15 // C
  lddw r1, 0x4000130f0
  lddw r2, 0x400007b8f
  call 0x780e4c15 // D
  lddw r3, 0x400007b8f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013120
  lddw r2, 0x400007c58
  call 0x780e4c15 // SQ
  lddw r1, 0x400013150
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013180
  lddw r2, 0x400007d60
  call 0x780e4c15 // S
  lddw r1, 0x400013238
  lddw r2, 0x400007ef2
  call 0x780e4c15 // R
  lddw r1, 0x400013268
  lddw r2, 0x400007e48
  call 0x780e4c15 // C
  lddw r1, 0x400013298
  lddw r2, 0x400007f77
  call 0x780e4c15 // D
  lddw r3, 0x400007f77
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000132c8
  lddw r2, 0x400008040
  call 0x780e4c15 // SQ
  lddw r1, 0x4000132f8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013328
  lddw r2, 0x400008148
  call 0x780e4c15 // S
  lddw r1, 0x4000133e0
  lddw r2, 0x4000082da
  call 0x780e4c15 // R
  lddw r1, 0x400013410
  lddw r2, 0x400008230
  call 0x780e4c15 // C
  lddw r1, 0x400013440
  lddw r2, 0x40000835f
  call 0x780e4c15 // D
  lddw r3, 0x40000835f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013470
  lddw r2, 0x400008428
  call 0x780e4c15 // SQ
  lddw r1, 0x4000134a0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000134d0
  lddw r2, 0x400008530
  call 0x780e4c15 // S
  lddw r1, 0x400013588
  lddw r2, 0x4000086c2
  call 0x780e4c15 // R
  lddw r1, 0x4000135b8
  lddw r2, 0x400008618
  call 0x780e4c15 // C
  lddw r1, 0x4000135e8
  lddw r2, 0x400008747
  call 0x780e4c15 // D
  lddw r3, 0x400008747
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013618
  lddw r2, 0x400008810
  call 0x780e4c15 // SQ
  lddw r1, 0x400013648
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013678
  lddw r2, 0x400008918
  call 0x780e4c15 // S
  lddw r1, 0x400013730
  lddw r2, 0x400008aaa
  call 0x780e4c15 // R
  lddw r1, 0x400013760
  lddw r2, 0x400008a00
  call 0x780e4c15 // C
  lddw r1, 0x400013790
  lddw r2, 0x400008b2f
  call 0x780e4c15 // D
  lddw r3, 0x400008b2f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000137c0
  lddw r2, 0x400008bf8
  call 0x780e4c15 // SQ
  lddw r1, 0x4000137f0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013820
  lddw r2, 0x400008d00
  call 0x780e4c15 // S
  lddw r1, 0x4000138d8
  lddw r2, 0x400008e92
  call 0x780e4c15 // R
  lddw r1, 0x400013908
  lddw r2, 0x400008de8
  call 0x780e4c15 // C
  lddw r1, 0x400013938
  lddw r2, 0x400008f17
  call 0x780e4c15 // D
  lddw r3, 0x400008f17
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013968
  lddw r2, 0x400008fe0
  call 0x780e4c15 // SQ
  lddw r1, 0x400013998
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000139c8
  lddw r2, 0x4000090e8
  call 0x780e4c15 // S
  lddw r1, 0x400013a80
  lddw r2, 0x40000927a
  call 0x780e4c15 // R
  lddw r1, 0x400013ab0
  lddw r2, 0x4000091d0
  call 0x780e4c15 // C
  lddw r1, 0x400013ae0
  lddw r2, 0x4000092ff
  call 0x780e4c15 // D
  lddw r3, 0x4000092ff
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013b10
  lddw r2, 0x4000093c8
  call 0x780e4c15 // SQ
  lddw r1, 0x400013b40
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013b70
  lddw r2, 0x4000094d0
  call 0x780e4c15 // S
  lddw r1, 0x400013c28
  lddw r2, 0x400009662
  call 0x780e4c15 // R
  lddw r1, 0x400013c58
  lddw r2, 0x4000095b8
  call 0x780e4c15 // C
  lddw r1, 0x400013c88
  lddw r2, 0x4000096e7
  call 0x780e4c15 // D
  lddw r3, 0x4000096e7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013cb8
  lddw r2, 0x4000097b0
  call 0x780e4c15 // SQ
  lddw r1, 0x400013ce8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013d18
  lddw r2, 0x4000098b8
  call 0x780e4c15 // S
  lddw r1, 0x400013dd0
  lddw r2, 0x400009a4a
  call 0x780e4c15 // R
  lddw r1, 0x400013e00
  lddw r2, 0x4000099a0
  call 0x780e4c15 // C
  lddw r1, 0x400013e30
  lddw r2, 0x400009acf
  call 0x780e4c15 // D
  lddw r3, 0x400009acf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400013e60
  lddw r2, 0x400009b98
  call 0x780e4c15 // SQ
  lddw r1, 0x400013e90
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400013ec0
  lddw r2, 0x400009ca0
  call 0x780e4c15 // S
  lddw r1, 0x400013f78
  lddw r2, 0x400009e32
  call 0x780e4c15 // R
  lddw r1, 0x400013fa8
  lddw r2, 0x400009d88
  call 0x780e4c15 // C
  lddw r1, 0x400013fd8
  lddw r2, 0x400009eb7
  call 0x780e4c15 // D
  lddw r3, 0x400009eb7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014008
  lddw r2, 0x400009f80
  call 0x780e4c15 // SQ
  lddw r1, 0x400014038
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014068
  lddw r2, 0x40000a088
  call 0x780e4c15 // S
  lddw r1, 0x400014120
  lddw r2, 0x40000a21a
  call 0x780e4c15 // R
  lddw r1, 0x400014150
  lddw r2, 0x40000a170
  call 0x780e4c15 // C
  lddw r1, 0x400014180
  lddw r2, 0x40000a29f
  call 0x780e4c15 // D
  lddw r3, 0x40000a29f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000141b0
  lddw r2, 0x40000a368
  call 0x780e4c15 // SQ
  lddw r1, 0x4000141e0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014210
  lddw r2, 0x40000a470
  call 0x780e4c15 // S
  lddw r1, 0x4000142c8
  lddw r2, 0x40000a602
  call 0x780e4c15 // R
  lddw r1, 0x4000142f8
  lddw r2, 0x40000a558
  call 0x780e4c15 // C
  lddw r1, 0x400014328
  lddw r2, 0x40000a687
  call 0x780e4c15 // D
  lddw r3, 0x40000a687
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014358
  lddw r2, 0x40000a750
  call 0x780e4c15 // SQ
  lddw r1, 0x400014388
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000143b8
  lddw r2, 0x40000a858
  call 0x780e4c15 // S
  lddw r1, 0x400014470
  lddw r2, 0x40000a9ea
  call 0x780e4c15 // R
  lddw r1, 0x4000144a0
  lddw r2, 0x40000a940
  call 0x780e4c15 // C
  lddw r1, 0x4000144d0
  lddw r2, 0x40000aa6f
  call 0x780e4c15 // D
  lddw r3, 0x40000aa6f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014500
  lddw r2, 0x40000ab38
  call 0x780e4c15 // SQ
  lddw r1, 0x400014530
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014560
  lddw r2, 0x40000ac40
  call 0x780e4c15 // S
  lddw r1, 0x400014618
  lddw r2, 0x40000add2
  call 0x780e4c15 // R
  lddw r1, 0x400014648
  lddw r2, 0x40000ad28
  call 0x780e4c15 // C
  lddw r1, 0x400014678
  lddw r2, 0x40000ae57
  call 0x780e4c15 // D
  lddw r3, 0x40000ae57
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000146a8
  lddw r2, 0x40000af20
  call 0x780e4c15 // SQ
  lddw r1, 0x4000146d8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014708
  lddw r2, 0x40000b028
  call 0x780e4c15 // S
  lddw r1, 0x4000147c0
  lddw r2, 0x40000b1ba
  call 0x780e4c15 // R
  lddw r1, 0x4000147f0
  lddw r2, 0x40000b110
  call 0x780e4c15 // C
  lddw r1, 0x400014820
  lddw r2, 0x40000b23f
  call 0x780e4c15 // D
  lddw r3, 0x40000b23f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014850
  lddw r2, 0x40000b308
  call 0x780e4c15 // SQ
  lddw r1, 0x400014880
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000148b0
  lddw r2, 0x40000b410
  call 0x780e4c15 // S
  lddw r1, 0x400014968
  lddw r2, 0x40000b5a2
  call 0x780e4c15 // R
  lddw r1, 0x400014998
  lddw r2, 0x40000b4f8
  call 0x780e4c15 // C
  lddw r1, 0x4000149c8
  lddw r2, 0x40000b627
  call 0x780e4c15 // D
  lddw r3, 0x40000b627
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000149f8
  lddw r2, 0x40000b6f0
  call 0x780e4c15 // SQ
  lddw r1, 0x400014a28
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014a58
  lddw r2, 0x40000b7f8
  call 0x780e4c15 // S
  lddw r1, 0x400014b10
  lddw r2, 0x40000b98a
  call 0x780e4c15 // R
  lddw r1, 0x400014b40
  lddw r2, 0x40000b8e0
  call 0x780e4c15 // C
  lddw r1, 0x400014b70
  lddw r2, 0x40000ba0f
  call 0x780e4c15 // D
  lddw r3, 0x40000ba0f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014ba0
  lddw r2, 0x40000bad8
  call 0x780e4c15 // SQ
  lddw r1, 0x400014bd0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014c00
  lddw r2, 0x40000bbe0
  call 0x780e4c15 // S
  lddw r1, 0x400014cb8
  lddw r2, 0x40000bd72
  call 0x780e4c15 // R
  lddw r1, 0x400014ce8
  lddw r2, 0x40000bcc8
  call 0x780e4c15 // C
  lddw r1, 0x400014d18
  lddw r2, 0x40000bdf7
  call 0x780e4c15 // D
  lddw r3, 0x40000bdf7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014d48
  lddw r2, 0x40000bec0
  call 0x780e4c15 // SQ
  lddw r1, 0x400014d78
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014da8
  lddw r2, 0x40000bfc8
  call 0x780e4c15 // S
  lddw r1, 0x400014e60
  lddw r2, 0x40000c15a
  call 0x780e4c15 // R
  lddw r1, 0x400014e90
  lddw r2, 0x40000c0b0
  call 0x780e4c15 // C
  lddw r1, 0x400014ec0
  lddw r2, 0x40000c1df
  call 0x780e4c15 // D
  lddw r3, 0x40000c1df
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400014ef0
  lddw r2, 0x40000c2a8
  call 0x780e4c15 // SQ
  lddw r1, 0x400014f20
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400014f50
  lddw r2, 0x40000c3b0
  call 0x780e4c15 // S
  lddw r1, 0x400015008
  lddw r2, 0x40000c542
  call 0x780e4c15 // R
  lddw r1, 0x400015038
  lddw r2, 0x40000c498
  call 0x780e4c15 // C
  lddw r1, 0x400015068
  lddw r2, 0x40000c5c7
  call 0x780e4c15 // D
  lddw r3, 0x40000c5c7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015098
  lddw r2, 0x40000c690
  call 0x780e4c15 // SQ
  lddw r1, 0x4000150c8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000150f8
  lddw r2, 0x40000c798
  call 0x780e4c15 // S
  lddw r1, 0x4000151b0
  lddw r2, 0x40000c92a
  call 0x780e4c15 // R
  lddw r1, 0x4000151e0
  lddw r2, 0x40000c880
  call 0x780e4c15 // C
  lddw r1, 0x400015210
  lddw r2, 0x40000c9af
  call 0x780e4c15 // D
  lddw r3, 0x40000c9af
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015240
  lddw r2, 0x40000ca78
  call 0x780e4c15 // SQ
  lddw r1, 0x400015270
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000152a0
  lddw r2, 0x40000cb80
  call 0x780e4c15 // S
  lddw r1, 0x400015358
  lddw r2, 0x40000cd12
  call 0x780e4c15 // R
  lddw r1, 0x400015388
  lddw r2, 0x40000cc68
  call 0x780e4c15 // C
  lddw r1, 0x4000153b8
  lddw r2, 0x40000cd97
  call 0x780e4c15 // D
  lddw r3, 0x40000cd97
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000153e8
  lddw r2, 0x40000ce60
  call 0x780e4c15 // SQ
  lddw r1, 0x400015418
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015448
  lddw r2, 0x40000cf68
  call 0x780e4c15 // S
  lddw r1, 0x400015500
  lddw r2, 0x40000d0fa
  call 0x780e4c15 // R
  lddw r1, 0x400015530
  lddw r2, 0x40000d050
  call 0x780e4c15 // C
  lddw r1, 0x400015560
  lddw r2, 0x40000d17f
  call 0x780e4c15 // D
  lddw r3, 0x40000d17f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015590
  lddw r2, 0x40000d248
  call 0x780e4c15 // SQ
  lddw r1, 0x4000155c0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000155f0
  lddw r2, 0x40000d350
  call 0x780e4c15 // S
  lddw r1, 0x4000156a8
  lddw r2, 0x40000d4e2
  call 0x780e4c15 // R
  lddw r1, 0x4000156d8
  lddw r2, 0x40000d438
  call 0x780e4c15 // C
  lddw r1, 0x400015708
  lddw r2, 0x40000d567
  call 0x780e4c15 // D
  lddw r3, 0x40000d567
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015738
  lddw r2, 0x40000d630
  call 0x780e4c15 // SQ
  lddw r1, 0x400015768
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015798
  lddw r2, 0x40000d738
  call 0x780e4c15 // S
  lddw r1, 0x400015850
  lddw r2, 0x40000d8ca
  call 0x780e4c15 // R
  lddw r1, 0x400015880
  lddw r2, 0x40000d820
  call 0x780e4c15 // C
  lddw r1, 0x4000158b0
  lddw r2, 0x40000d94f
  call 0x780e4c15 // D
  lddw r3, 0x40000d94f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000158e0
  lddw r2, 0x40000da18
  call 0x780e4c15 // SQ
  lddw r1, 0x400015910
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015940
  lddw r2, 0x40000db20
  call 0x780e4c15 // S
  lddw r1, 0x4000159f8
  lddw r2, 0x40000dcb2
  call 0x780e4c15 // R
  lddw r1, 0x400015a28
  lddw r2, 0x40000dc08
  call 0x780e4c15 // C
  lddw r1, 0x400015a58
  lddw r2, 0x40000dd37
  call 0x780e4c15 // D
  lddw r3, 0x40000dd37
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015a88
  lddw r2, 0x40000de00
  call 0x780e4c15 // SQ
  lddw r1, 0x400015ab8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015ae8
  lddw r2, 0x40000df08
  call 0x780e4c15 // S
  lddw r1, 0x400015ba0
  lddw r2, 0x40000e09a
  call 0x780e4c15 // R
  lddw r1, 0x400015bd0
  lddw r2, 0x40000dff0
  call 0x780e4c15 // C
  lddw r1, 0x400015c00
  lddw r2, 0x40000e11f
  call 0x780e4c15 // D
  lddw r3, 0x40000e11f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015c30
  lddw r2, 0x40000e1e8
  call 0x780e4c15 // SQ
  lddw r1, 0x400015c60
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015c90
  lddw r2, 0x40000e2f0
  call 0x780e4c15 // S
  lddw r1, 0x400015d48
  lddw r2, 0x40000e482
  call 0x780e4c15 // R
  lddw r1, 0x400015d78
  lddw r2, 0x40000e3d8
  call 0x780e4c15 // C
  lddw r1, 0x400015da8
  lddw r2, 0x40000e507
  call 0x780e4c15 // D
  lddw r3, 0x40000e507
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015dd8
  lddw r2, 0x40000e5d0
  call 0x780e4c15 // SQ
  lddw r1, 0x400015e08
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015e38
  lddw r2, 0x40000e6d8
  call 0x780e4c15 // S
  lddw r1, 0x400015ef0
  lddw r2, 0x40000e86a
  call 0x780e4c15 // R
  lddw r1, 0x400015f20
  lddw r2, 0x40000e7c0
  call 0x780e4c15 // C
  lddw r1, 0x400015f50
  lddw r2, 0x40000e8ef
  call 0x780e4c15 // D
  lddw r3, 0x40000e8ef
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400015f80
  lddw r2, 0x40000e9b8
  call 0x780e4c15 // SQ
  lddw r1, 0x400015fb0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400015fe0
  lddw r2, 0x40000eac0
  call 0x780e4c15 // S
  lddw r1, 0x400016098
  lddw r2, 0x40000ec52
  call 0x780e4c15 // R
  lddw r1, 0x4000160c8
  lddw r2, 0x40000eba8
  call 0x780e4c15 // C
  lddw r1, 0x4000160f8
  lddw r2, 0x40000ecd7
  call 0x780e4c15 // D
  lddw r3, 0x40000ecd7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400016128
  lddw r2, 0x40000eda0
  call 0x780e4c15 // SQ
  lddw r1, 0x400016158
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016188
  lddw r2, 0x40000eea8
  call 0x780e4c15 // S
  lddw r1, 0x400016240
  lddw r2, 0x40000f03a
  call 0x780e4c15 // R
  lddw r1, 0x400016270
  lddw r2, 0x40000ef90
  call 0x780e4c15 // C
  lddw r1, 0x4000162a0
  lddw r2, 0x40000f0bf
  call 0x780e4c15 // D
  lddw r3, 0x40000f0bf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000162d0
  lddw r2, 0x40000f188
  call 0x780e4c15 // SQ
  lddw r1, 0x400016300
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016330
  lddw r2, 0x40000f290
  call 0x780e4c15 // S
  lddw r1, 0x4000163e8
  lddw r2, 0x40000f422
  call 0x780e4c15 // R
  lddw r1, 0x400016418
  lddw r2, 0x40000f378
  call 0x780e4c15 // C
  lddw r1, 0x400016448
  lddw r2, 0x40000f4a7
  call 0x780e4c15 // D
  lddw r3, 0x40000f4a7
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400016478
  lddw r2, 0x40000f570
  call 0x780e4c15 // SQ
  lddw r1, 0x4000164a8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000164d8
  lddw r2, 0x40000f678
  call 0x780e4c15 // S
  lddw r1, 0x400016590
  lddw r2, 0x40000f80a
  call 0x780e4c15 // R
  lddw r1, 0x4000165c0
  lddw r2, 0x40000f760
  call 0x780e4c15 // C
  lddw r1, 0x4000165f0
  lddw r2, 0x40000f88f
  call 0x780e4c15 // D
  lddw r3, 0x40000f88f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400016620
  lddw r2, 0x40000f958
  call 0x780e4c15 // SQ
  lddw r1, 0x400016650
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016680
  lddw r2, 0x40000fa60
  call 0x780e4c15 // S
  lddw r1, 0x400016738
  lddw r2, 0x40000fbf2
  call 0x780e4c15 // R
  lddw r1, 0x400016768
  lddw r2, 0x40000fb48
  call 0x780e4c15 // C
  lddw r1, 0x400016798
  lddw r2, 0x40000fc77
  call 0x780e4c15 // D
  lddw r3, 0x40000fc77
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x4000167c8
  lddw r2, 0x40000fd40
  call 0x780e4c15 // SQ
  lddw r1, 0x4000167f8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016828
  lddw r2, 0x40000fe48
  call 0x780e4c15 // S
  lddw r1, 0x4000168e0
  lddw r2, 0x40000ffda
  call 0x780e4c15 // R
  lddw r1, 0x400016910
  lddw r2, 0x40000ff30
  call 0x780e4c15 // C
  lddw r1, 0x400016940
  lddw r2, 0x40001005f
  call 0x780e4c15 // D
  lddw r3, 0x40001005f
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400016970
  lddw r2, 0x400010128
  call 0x780e4c15 // SQ
  lddw r1, 0x4000169a0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000169d0
  lddw r2, 0x400010230
  call 0x780e4c15 // S
  lddw r1, 0x400016a88
  lddw r2, 0x4000103c2
  call 0x780e4c15 // R
  lddw r1, 0x400016ab8
  lddw r2, 0x400010318
  call 0x780e4c15 // C
  lddw r1, 0x400016ae8
  lddw r2, 0x400010447
  call 0x780e4c15 // D
  lddw r3, 0x400010447
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 664], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 672], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 680], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 688], r4
  lddw r1, 0x400016b18
  lddw r2, 0x400010510
  call 0x780e4c15 // SQ
  lddw r1, 0x400016b48
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016b78
  lddw r2, 0x400010618
  call 0x780e4c15 // S
  lddw r1, 0x400016c30
  lddw r2, 0x400010a6a
  call 0x780e4c15 // R
  lddw r1, 0x400016c60
  lddw r2, 0x400010700
  call 0x780e4c15 // C
  lddw r1, 0x400016c90
  lddw r2, 0x400010aef
  call 0x780e4c15 // D
  lddw r3, 0x400010aef
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r1, 0x400016ed8
  lddw r2, 0x400016e10
  call 0x780e4c15 // SQ
  lddw r1, 0x400016f08
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016f38
  lddw r2, 0x400016cc0
  call 0x780e4c15 // C
  lddw r1, 0x400016f68
  lddw r2, 0x400010c3d
  call 0x780e4c15 // Y
  lddw r3, 0x400010c3d
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x400016f98
  lddw r2, 0x400016e10
  call 0x780e4c15 // SQ
  lddw r1, 0x400016fc8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400016ff8
  lddw r2, 0x400016d24
  call 0x780e4c15 // C
  lddw r1, 0x400017028
  lddw r2, 0x400010d03
  call 0x780e4c15 // Y
  lddw r3, 0x400010d03
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x4000170a0
  lddw r2, 0x400017058
  call 0x780e4c15 // SQ
  lddw r1, 0x4000170d0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400017100
  lddw r2, 0x400016da8
  call 0x780e4c15 // C
  lddw r1, 0x400017858
  lddw r2, 0x400016d88
  call 0x780e4c15 // zt
  lddw r1, 0x400017950
  lddw r2, 0x400016cc0
  call 0x780e4c15 // R
  lddw r1, 0x400017980
  lddw r2, 0x400016d24
  call 0x780e4c15 // zt
  lddw r1, 0x400017a18
  lddw r2, 0x400016cc0
  call 0x780e4c15 // R
  lddw r1, 0x400017a48
  lddw r2, 0x400017347
  call 0x780e4c15 // Y
  lddw r3, 0x400017347
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x400016d24
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 1438], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 1446], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 1454], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 1462], r4
  lddw r3, 0x400016d88
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 1404], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 1412], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 1420], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 1428], r4
  lddw r1, 0x400017b40
  lddw r2, 0x400017a78
  call 0x780e4c15 // SQ
  lddw r1, 0x400017b70
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400017ba0
  lddw r2, 0x400017130
  call 0x780e4c15 // C
  lddw r1, 0x400017bd0
  lddw r2, 0x400017495
  call 0x780e4c15 // Y
  lddw r3, 0x400017495
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x400017c00
  lddw r2, 0x400017a78
  call 0x780e4c15 // SQ
  lddw r1, 0x400017c30
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400017c60
  lddw r2, 0x400017194
  call 0x780e4c15 // C
  lddw r1, 0x400017c90
  lddw r2, 0x40001755b
  call 0x780e4c15 // Y
  lddw r3, 0x40001755b
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x400017d08
  lddw r2, 0x400017cc0
  call 0x780e4c15 // SQ
  lddw r1, 0x400017d38
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400017d68
  lddw r2, 0x400017218
  call 0x780e4c15 // C
  lddw r1, 0x4000184c0
  lddw r2, 0x4000171f8
  call 0x780e4c15 // zt
  lddw r1, 0x4000185b8
  lddw r2, 0x400017130
  call 0x780e4c15 // R
  lddw r1, 0x4000185e8
  lddw r2, 0x400017194
  call 0x780e4c15 // zt
  lddw r1, 0x400018680
  lddw r2, 0x400017130
  call 0x780e4c15 // R
  lddw r1, 0x4000186b0
  lddw r2, 0x400017faf
  call 0x780e4c15 // Y
  lddw r3, 0x400017faf
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x400017194
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3478], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3486], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3494], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3502], r4
  lddw r3, 0x4000171f8
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3444], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3452], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3460], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3468], r4
  lddw r1, 0x4000187a8
  lddw r2, 0x4000186e0
  call 0x780e4c15 // SQ
  lddw r1, 0x4000187d8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400018808
  lddw r2, 0x400017d98
  call 0x780e4c15 // C
  lddw r1, 0x400018838
  lddw r2, 0x4000180fd
  call 0x780e4c15 // Y
  lddw r3, 0x4000180fd
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x400018868
  lddw r2, 0x4000186e0
  call 0x780e4c15 // SQ
  lddw r1, 0x400018898
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000188c8
  lddw r2, 0x400017dfc
  call 0x780e4c15 // C
  lddw r1, 0x4000188f8
  lddw r2, 0x4000181c3
  call 0x780e4c15 // Y
  lddw r3, 0x4000181c3
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x400018970
  lddw r2, 0x400018928
  call 0x780e4c15 // SQ
  lddw r1, 0x4000189a0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x4000189d0
  lddw r2, 0x400017e80
  call 0x780e4c15 // C
  lddw r1, 0x400019110
  lddw r2, 0x400017e60
  call 0x780e4c15 // zt
  lddw r1, 0x400019208
  lddw r2, 0x400017d98
  call 0x780e4c15 // R
  lddw r1, 0x400019238
  lddw r2, 0x400017dfc
  call 0x780e4c15 // zt
  lddw r1, 0x4000192d0
  lddw r2, 0x400017d98
  call 0x780e4c15 // R
  lddw r1, 0x400019300
  lddw r2, 0x400018bff
  call 0x780e4c15 // Y
  lddw r3, 0x400018bff
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 800], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 808], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 816], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 824], r4
  lddw r3, 0x400017dfc
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3454], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3462], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3470], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3478], r4
  lddw r3, 0x400017e60
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 3420], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 3428], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 3436], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 3444], r4
  lddw r1, 0x4000193f8
  lddw r2, 0x400019330
  call 0x780e4c15 // SQ
  lddw r1, 0x400019428
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400019458
  lddw r2, 0x400018a00
  call 0x780e4c15 // C
  lddw r1, 0x400019488
  lddw r2, 0x400018d4d
  call 0x780e4c15 // Y
  lddw r3, 0x400018d4d
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 698], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 706], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 714], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 722], r4
  lddw r1, 0x4000194b8
  lddw r2, 0x400019330
  call 0x780e4c15 // SQ
  lddw r1, 0x4000194e8
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400019518
  lddw r2, 0x400018a68
  call 0x780e4c15 // C
  lddw r1, 0x400019548
  lddw r2, 0x400018e13
  call 0x780e4c15 // Y
  lddw r3, 0x400018e13
  ldxdw r4, [r3 + 0]
  stxdw [r3 + 732], r4
  ldxdw r4, [r3 + 8]
  stxdw [r3 + 740], r4
  ldxdw r4, [r3 + 16]
  stxdw [r3 + 748], r4
  ldxdw r4, [r3 + 24]
  stxdw [r3 + 756], r4
  lddw r1, 0x4000195c0
  lddw r2, 0x400019578
  call 0x780e4c15 // SQ
  lddw r1, 0x4000195f0
  lddw r2, 0x400000089
  call 0x780e4c15 // B
  lddw r1, 0x400019620
  lddw r2, 0x400018ad0
  call 0x780e4c15 // C
  lddw r1, 0x400019740
  lddw r2, 0x400019692
  call 0x780e4c15 // zt
  lddw r1, 0x4000197b8
  lddw r2, 0x4000196b8
  call 0x780e4c15 // R
  lddw r1, 0x4000197e8
  lddw r2, 0x4000196fa
  call 0x780e4c15 // zt
  lddw r1, 0x400019860
  lddw r2, 0x4000196b8
  call 0x780e4c15 // R
  lddw r1, 0x400019890
  lddw r2, 0x4000196fa
  call 0x780e4c15 // zt
  lddw r1, 0x400019908
  lddw r2, 0x4000196b8
  call 0x780e4c15 // R
  lddw r1, 0x400019938
  lddw r2, 0x400019720
  call 0x780e4c15 // OUT
  exit
