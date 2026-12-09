#!/bin/bash
# Which features of Agave 5426d0ee Firedancer 63597192 does not know or implement.
# A feature is a top-level `pub mod` of feature-set/src/lib.rs with its own declare_id! (indented by 4 spaces). Ids in modules
# nested deeper are other addresses, not features, for example
# BM11F4hq... (vote_state_v4::stake_program_buffer).
A=${1:-~/agave-edge/src/agave/feature-set/src/lib.rs}; F=${2:-~/shared/firedancer/U/src/flamenco/features/feature_map.json}
grep -E '^pub mod [a-z0-9_]+ \{|^    [a-z_:]*declare_id!\("[A-Za-z0-9]+"\)' $A \
  | sed -E 's/^pub mod ([a-z0-9_]+) \{.*/MOD \1/; s/^ +[a-z_:]*declare_id!\("([A-Za-z0-9]+)"\).*/\1/' \
  | awk '/^MOD/{m=$2;next}{print $1, m}' | sort > /tmp/ct-a
grep -oE '"name":"[a-z0-9_]+","implemented":[01],"pubkey":"[A-Za-z0-9]+"' $F | sed -E 's/.*name":"([a-z0-9_]+)","implemented":([01]),"pubkey":"([A-Za-z0-9]+)"/\3 \1 \2/' | sort > /tmp/ct-f
echo "Agave features: $(wc -l < /tmp/ct-a), Firedancer feature map: $(wc -l < /tmp/ct-f)"
echo "--- in Agave, unknown to Firedancer"; join -v1 /tmp/ct-a /tmp/ct-f
echo "--- in Agave, not implemented in Firedancer"; join /tmp/ct-a /tmp/ct-f | awk '$4==0'
rm -f /tmp/ct-a /tmp/ct-f
