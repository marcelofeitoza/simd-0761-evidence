# Pass rules, written 2026-12-08 before the cluster was started

Nodes: A1 and A2 run patched Agave (P), AU runs untouched Agave (U), FP runs patched Firedancer (full client). One per
machine, equal stake, so each leads about a quarter of the slots. B is the first slot of the epoch in which the feature is
active. "Frozen" means: Agave logged `bank frozen: <slot> hash: <h>`; Firedancer logged `slot <s>: bank hash matches, footer
declares <h>, executed <h>` for a block it replayed. A block Firedancer made itself carries its hash in its footer, which the
Agave nodes check when they replay it.

| # | check | pass rule |
|---|---|---|
| 1 | Before activation all agree | Every slot before B that two or more nodes froze has one bank hash on all of them. At least 3,000 such slots frozen by all four. No mismatch line in any log before B |
| 2 | Patched nodes never differ | Over the whole run, every slot frozen by two or more patched nodes (A1, A2, FP, and AU's machine once it runs P) has one bank hash. No mismatch line in a patched node's log. Restarted nodes included, slots frozen again included |
| 3 | The untouched node diverges exactly at activation | AU agrees on every slot before B. The first slot where it differs or refuses is the first slot at or after B that has a block in the finalized chain, and its log says so |
| 4 | Activation by a signed transaction | The feature account is created by a transaction signed by the feature's key; afterwards the account says active since B on every Agave P node |
| 5 | Traffic does what the proposal says | Every landed transaction of the generator has the outcome of its class (table in README). 0 unexpected. Before B: every call with `parameters = 1` fails with InvalidParameters. From B on: correct hashes for all 12 input counts in both byte orders, all 96 test vectors, every malformed call with its own outcome. Each class at least 100 times before and after B, each malformed case at least 3 times after B |
| 6 | Price | For n = 1 to 12, the smallest compute-unit limit at which a call succeeds is the same for `parameters` 0 and 1. On chain, that limit succeeds and one unit less fails, for both values |
| 7 | Missed slots under load | Windows of 10 minutes, after activation: 4 cycles of idle (no transactions), BN254 load, BLS12-381 load (the same transactions, same compute units, the other parameter value). A slot is missed if the leader schedule has it and the finalized chain has no block in it. Windows that overlap a restart, netem, or a node being down are left out. Pass: a one-sided Fisher exact test of "BLS12-381 misses more" gives p >= 0.05 against BN254 and against idle. The report gives the slot counts, rates, 95 % intervals, and the smallest difference these counts can detect |
| 8 | Restarts | (a) An Agave P node killed with SIGKILL during the epoch in which the feature is pending, restarted in the same epoch. (b) An Agave P node restarted from a full snapshot taken before B, all later snapshots moved away. (c) The same from a snapshot taken after B. (d) AU's machine restarted with P on its own ledger. Pass: rule 2 holds for the slots each one freezes after the restart, and each reaches the cluster's finalized slot again |
| 9 | Delay and loss | 100 ms +- 20 ms delay and 2 % loss on everything one machine sends to the others, 15 minutes, traffic running. Pass: rule 2 holds and the finalized slot keeps moving. Missed slots are reported, not judged |
| 10 | Controls must fail | N (P without the three lines of the gate) must diverge at the first slot it replays that has a correct call with `parameters = 1`, and not before. W (P with one wrong digit in one constant of the 12-input hash) must agree before B and diverge at the first slot at or after B with a successful 12-input BLS12-381 hash, and not before. If a control does not diverge, the whole run fails: the comparison would be blind |

Nothing is loosened after the run starts. A failed rule is reported with its cause.
