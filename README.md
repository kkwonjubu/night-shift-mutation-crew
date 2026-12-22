# Night Shift Mutation Crew

**Passing tests can still miss bugs. While you sleep, this crew breaks your Rust code on purpose, finds the breaks no test notices, writes the missing tests, and merges only what passes the checks.**

[Demo video](https://youtu.be/p8ISWfJ27YA) · [Latest report](runs/night1223/morning-report.md) · [SonarQube Cloud](https://sonarcloud.io/project/overview?id=kkwonjubu_night-shift-mutation-crew) · [All run logs](runs/README.md)

## What it did

| Run | Worked alone | Tests accepted | Breaks no test noticed | SonarQube gate |
| --- | --- | --- | --- | --- |
| **[shift1222](runs/shift1222/morning-report.md)** | 6 h 17 min, by day | 52 for `xh`, one of them bad | `xh`: 136 of 859 → 83 of 859 without the bad one | passed on [PR 58](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/58) after the bad test came out; we merged it, not the crew |
| [night1223](runs/README.md#night1223--the-breaks-that-were-left-and-four-tests-that-never-ended) (latest) | 3 h 29 min, only the breaks that were left | 31 for `fd`; 26 of those breaks had been solved in night1218 and 3 are in code we planted | `fd`: 61 of 542 → 29 of 542 | passed; the crew merged [PR 64](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/64) by itself |
| [night1218](runs/README.md#night1218--the-first-6-hour-unattended-run) | 6 h 41 min | 68 for `fd`, 11 for `xh` | `fd`: 99 of 526 → 38 of 533, measured the next morning | not pushed |
| [night1220a](runs/night1220a/morning-report.md) | 1 h 34 min | 31 for `fd` | `fd`: 99 of 526 → 58 of 539 | passed; the crew merged [PR 22](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/22) by itself |
| [night1220b](runs/README.md#night1220b--six-hours-on-xh-one-stop-of-our-own-and-a-merge-after-the-restart) | about 6 h | 88 for `xh` | not measured: our own launcher stopped it | passed; the crew merged [PR 26](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/26) after we restarted it |

A *break* is one small change to the code, such as `<` turned into `<=` (a mutant). If every test still passes, nobody would notice that bug. The totals grow a little because the new tests add some lines that can be broken too.

One real example, from a later night: in `xh`, that exact change in the zstd decoder throws away data that was already decoded when a download is cut short. No test noticed. The crew's test does ([PR 54](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/54)).

## For judges

| You score | Open this |
| --- | --- |
| Tirion and SonarQube | [The six times SonarQube stopped us](#sonarqube-stopped-us-six-times), and the gate on [`main`](https://sonarcloud.io/project/overview?id=kkwonjubu_night-shift-mutation-crew) |
| Omega | [A six-hour log](runs/night1218/night-shift.log), [a crew killed mid-task and resumed](runs/pull-the-plug-2/driver.txt), and [the same test for you to run, no keys needed](#pull-the-plug-yourself) |
| The two together | [PR 40](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/40), a drill with an issue we planted: the gate failed, the crew handed the issue to Tirion, Tirion fixed it, the gate passed and the crew merged ([log](runs/drill1220-gatefix5/events.jsonl)). [PR 26](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/26), real work: Tirion wrote 88 tests; the crew merged them after the gate passed (we had restarted it once) |
| Would a team leave it running? | [PR 54](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/54), a bug no test noticed, and [what went wrong](#would-you-leave-it-on) |
| Video | [Demo video, 2 min 30 s](https://youtu.be/p8ISWfJ27YA) |

The crew's pull requests say "they were not merged". The crew writes that text when it opens them; the pull request's state shows what happened later.

## How it works

You give the crew a project and one `cargo-mutants` result: the list of breaks its tests miss. For each break:

1. **Brief.** An Omega agent describes what a user would see go wrong.
2. **Write.** Tirion writes a test in a fresh copy of the project.
3. **Prove.** The test must pass on the real code and fail on the broken code. No proof, no test.
4. **Review.** A second Omega agent looks for weak or flaky tests and can send one back to Tirion with its reasons. In four overnight runs it flagged 41 tests: 29 were fixed on the second try and 12 were thrown away. Writer and reviewer are both DeepSeek V4.1 Flash, so a passed review never replaces the proof in step 3.

At the end of the shift:

5. **Check.** All new tests run together, 20 times, and the breaks are counted again.
6. **Gate.** The crew opens a pull request and waits for SonarQube Cloud. If the gate finds an issue in the crew's files, Omega briefs Tirion and Tirion fixes it. With auto-merge on, the crew merges only the exact commit that passed, and only into the branch you choose. Ours is an integration branch. Moving its tests to `main` is left to a person, and we have not done that yet.

**Where Omega works:** steps 1 to 4 are one Omega workflow for each break. Omega saves a checkpoint to disk after every step and resumes from it, so a killed crew does not repeat finished steps ([`flow()` in `agents/src/crew.ts`](agents/src/crew.ts)). Proof, merging and time limits are plain code, so no model can talk its way past them.

**Tirion on our own code:** 84 of the 92 commits here carry a `Tirion-Session` line (at `2000cea`, merges not counted). SonarQube Cloud checks each pull request to `main` with its unchanged "Sonar way" gate.

## SonarQube stopped us six times

This happened while we built the crew. Each time Tirion fixed the code in the next commit and the gate passed: 24 issues, all closed as fixed.

| PR | What SonarQube found | Failed | Fixed |
| --- | --- | --- | --- |
| [7](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/7) | A `throw` inside `finally` could replace a shift's first error, so the morning report could lose the real reason. Also a slow regular expression. | `306af4d` | `83b85b1` |
| [1](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/1) | Ten issues: six path traversal, two `PATH`, one sort, one slow regular expression | `d84c67c` | `c691c82` |
| [8](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/8) | Eight issues from one unclear, slow regular expression used in four places | `17c48e7` | `195e2a0` |
| [12](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/12) | A sort without a compare function, and a slow regular expression | `ca89249` | `126a2f6` |
| [5](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/5) | A sort without a compare function | `b8270a7` | `1cb4d92` |
| [29](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/29) | The same kind of sort | `ee5218c` | `82a3d0c` |

**No pull request from an unattended run has failed the gate yet.** On PR 58 it first did not run, because a test failed in CI. It passed once that test was gone. On PR 64 it did not run for the first push, because a coverage step in our CI failed; the later pushes passed. The failures on PR 33, 36, 38 and 40 are not in this table: we planted those issues to test the repair loop. On [PR 40](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/40) the crew handed the issue to Tirion, the gate passed, and the crew merged it ([log](runs/README.md#the-sonarqube-drills--drill1220-gatefix-to-drill1220-gatefix5)).

## Pull the plug yourself

You need Git and Node.js 22.18 or later. No keys and no Rust: the models are faked, the Omega checkpoints are real. These lines start a shift, kill it mid-task, start it again and show what it kept. It took 35 seconds on our Mac with the npm packages already downloaded. You can paste the whole block.

```sh
git clone https://github.com/kkwonjubu/night-shift-mutation-crew && cd night-shift-mutation-crew/agents
npm ci --ignore-scripts && npm run build

export NS_FAKE=1 NS_FAKE_PAUSE_MS=20000 NS_RUN_ID=plug-$(date +%H%M%S)
export NS_TMP_ROOT=/tmp/night-shift-$NS_RUN_ID
LOG=$PWD/runs/$NS_RUN_ID/night-shift.log

node dist/src/crew.js & CREW=$!
for i in $(seq 60); do
  grep -q 'pause fake writer' $LOG 2>/dev/null && break
  kill -0 $CREW 2>/dev/null || break
  sleep 1
done
grep -q 'pause fake writer' $LOG || echo "The crew did not reach the pause. Its log: $LOG"
kill -9 $CREW

node dist/src/crew.js
grep ' resume ' $LOG
awk '$4=="finished" && r==0 {done[$3 $5]=1; n++}
  $4=="started" && r>0 && done[$3 $5] {again++}
  $3=="shift" && $4=="resume" {r++}
  $4=="accepted" && seen[$3]++ {twice++}
  END {print r+0 " restart, " n+0 " steps finished before it, " again+0 " of them run again, " twice+0 " tests accepted twice"}' $LOG
```

You should see `retained: input, brief` and `resumed at write_primary`: the brief was finished, so it is not written again. The last line counts it from the log: `1 restart, 8 steps finished before it, 0 of them run again, 0 tests accepted twice`. To try again, paste from the first `export` line; each try gets a new run ID.

With real models, too, no finished step ran twice ([log](runs/pull-the-plug-2/driver.txt), [steps](docs/pull-the-plug.md#repeat-the-pull-the-plug-test)). That test needs keys and Rust.

## Would you leave it on?

- **Cost:** about $3 to $6 for six hours by the crew's own estimate, which is far too high for Omega. In shift1222 it counted $2.19 for Omega, while the key's own counter rose $0.06. You can set a budget for each tool; it stops early for the same reason.
- **Stop:** create a file named `STOP` and it ends before the next task.
- **Start safely:** let the crew push its branch but leave auto-merge off. It then only opens pull requests, and you merge them ([settings](docs/running.md)).

What went wrong so far:

- **One bad test stopped shift1222 from merging, and flattered its count.** The test builds a second `xh` by itself, which works only on our Mac. CI failed, so SonarQube did not run. We gave Tirion the CI error in a separate session and it chose to delete the test. Then the gate passed and we merged the other 51. The crew counted 136 → 60 missed breaks, but 24 breaks looked caught only because of that test. [Counted again](runs/README.md#shift1222--six-hours-by-day-and-a-test-that-builds-its-own-program) without it: 83. Since then Tirion has changed the crew so that it refuses such tests. In night1223, the first run with that change, there was none to refuse.
- **We miscounted `xh` until 22 December.** One test left a file behind, so later breaks looked caught. The original `xh` misses 247 breaks, not 195. [How we found it](runs/README.md#correction-2026-12-22--the-xh-missed-counts)
- **Tirion ran 875 commands outside its sandbox in our recorded runs**, and 406 more while we built the crew. We had let it approve its own requests: when it had to stop at each one, all five tries in our [first drill](runs/README.md#the-pull-the-plug-drills--drill1218-1-drill1218-2-and-drill1218-3) ended there. We read every command: none used the network or opened a key file. A new guard now refuses them. It only reads command text, and no run before shift1222 had it. [Details](docs/limits.md)
- **One night ran on after its key was empty:** 63 failed calls in a row. The crew still does not stop by itself when that happens. [night1222](runs/README.md#night1222--cut-short-by-our-own-key-limit)
- **The tests pin what your code does today.** If that is wrong, they pin the bug, so read them before you merge.
- **Four tests in night1223 never ended** and held the crew for 1 h 45 min until the time limits stopped them. The tests were written wrongly. [Which lines](runs/README.md#night1223--the-breaks-that-were-left-and-four-tests-that-never-ended)
- **Other faults we know and have not fixed:** the report gives the wrong reason for some rejections, and one failed request ends the crew's wait for SonarQube. [The list](docs/limits.md#known-faults-not-fixed-yet)

## Run it on your project

It needs macOS, Rust, Node.js, `cargo-mutants`, Tirion and an OpenRouter key: [setup and settings](docs/running.md).

Outside the product, Claude Code wrote Tirion's briefs, checked and committed its work, and merged our own code to `main`. Other AI models (GPT and Gemini) only reviewed plans and documents, and the video's narration is an AI voice. [MIT licence](LICENSE). `workload/` holds snapshots of [fd](https://github.com/sharkdp/fd) (MIT or Apache 2.0) and [xh](https://github.com/ducaale/xh) (MIT) under their own licences ([NOTICE](NOTICE)).
