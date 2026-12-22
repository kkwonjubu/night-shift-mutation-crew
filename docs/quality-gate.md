# Quality gate

Commands and file paths start at the root of the repository.

## The gate

SonarQube Cloud uses the built-in Sonar way quality gate, without changes.
The crew reads it and never changes it.
PR #1 first failed with 1 bug, 8 vulnerabilities and 1 code smell. The issues
were fixed in `c691c82`, and the gate passed.

That fix also broke the child PATH: it missed cargo-mutants, so every real
verdict became Error. All fake-mode tests still passed (see [Try the
pull-the-plug test without keys](pull-the-plug.md#try-the-pull-the-plug-test-without-keys)). One
real task exposed the problem. Commit `507dbe2` fixed it and added a test that fails on the old
code.

The main analysis of `0d1243a` is
`0d1243ac1b8a619f7b38239818820f2a3ede28fe`, analysis id
`9cac17fa-d6ec-4ed8-a47c-202125f3f8ef`, dated 2026-12-20 18:12 UTC, and the gate
response taken at the same time is `OK` — every condition passes and
`ignoredConditions` is `false`
([`gate_main_0d1243a.json`](../runs/sonarqube/gate_main_0d1243a.json),
[`analysis_main_0d1243a.json`](../runs/sonarqube/analysis_main_0d1243a.json)). The
`revision` comes from the analysis search, the first of these two requests; the
second is the gate itself:

    curl -s "https://sonarcloud.io/api/project_analyses/search?project=kkwonjubu_night-shift-mutation-crew&branch=main&ps=1"
    curl -s "https://sonarcloud.io/api/qualitygates/project_status?projectKey=kkwonjubu_night-shift-mutation-crew&branch=main"

| Condition | Threshold | Value at `0d1243a` | Status |
| --- | --- | --- | --- |
| `new_reliability_rating` | GT 1 | 1 | OK |
| `new_security_rating` | GT 1 | 1 | OK |
| `new_maintainability_rating` | GT 1 | 1 | OK |
| `new_coverage` | LT 80 | 89.9 | OK |
| `new_duplicated_lines_density` | GT 3 | 0.1 | OK |
| `new_security_hotspots_reviewed` | LT 100 | 100.0 | OK |

The period is `previous_version`, dated 2026-12-16 22:23 UTC. Check that the
analysis `revision` equals the commit you are looking at before reading the
status as that commit's result. `gate_main_3a74dca.json` is the earlier analysis
of `3a74dca`, and `gate_main_1219.json` the earlier one of `cd03e8b`
([`runs/sonarqube/gate_main_3a74dca.json`](../runs/sonarqube/gate_main_3a74dca.json));
the latest analysis of main is on
[SonarQube Cloud](https://sonarcloud.io/project/overview?id=kkwonjubu_night-shift-mutation-crew).

On pull request 12 the gate failed on `ca89249` with two issues in
`agents/src/crew.ts`. Tirion fixed both in `126a2f6`, and the gate on that commit
passed. The rows come from
[`issues_pr12_resolved.json`](../runs/sonarqube/issues_pr12_resolved.json) and
`git log -1 126a2f6`:

| Rule | Severity, type | File and line at `ca89249` | Message | Created → closed (UTC) | Resolution | Fix |
| --- | --- | --- | --- | --- | --- | --- |
| `typescript:S2871` | CRITICAL, BUG | `agents/src/crew.ts:1285` | Provide a compare function that depends on "String.localeCompare", to reliably sort elements alphabetically. | 2026-12-18 19:52:47 → 23:02:02 | `FIXED`, closed | `126a2f6`, Tirion `sess_073c3ba1ebda0a18` |
| `typescript:S8786` | MAJOR, CODE_SMELL | `agents/src/crew.ts:349` | Simplify this regular expression to reduce its runtime, as it has super-linear performance due to backtracking. | 2026-12-18 21:52:31 → 23:02:02 | `FIXED`, closed | `126a2f6`, Tirion `sess_073c3ba1ebda0a18` |

Both issues were created on the pull request and closed by the same commit: the
`SonarCloud Code Analysis` check on `ca89249` says "Quality Gate failed" and the one on
`126a2f6` says "Quality Gate passed" with 0 new issues
([`checkrun_ca89249.json`](../runs/sonarqube/checkrun_ca89249.json),
[`checkrun_126a2f6.json`](../runs/sonarqube/checkrun_126a2f6.json)).

### Analysis scope

SonarQube scans `crates`, `agents/src`, `workload/fd/src` and `workload/xh/src`
as source. It also includes `agents/test`, `workload/fd/tests` and
`workload/xh/tests` as test scope. The configuration excludes target,
node_modules and dist directories. The scan leaves out the CI files that came with the `fd` and
`xh` snapshots (`workload/fd/.github`, `workload/xh/.github`): they are upstream's files, and GitHub does not run
them from there. An earlier scan that included fd's CI file reported 4 vulnerabilities in it. We have not fixed
them, and no gate result here covers them.

## Fault-injection verification

The three real runs above never failed the gate, so the fix-after-a-failure path
had no real failure to exercise. A separate, disclosed run covers it:
`NS_DRILL_SONAR_ISSUE=1` makes the crew plant one known issue (`rust:S1764`) on
purpose, in the first accepted Rust file of a target. It is a drill, not a real
failure, and its records say so — the `start` event carries
`"drill":"sonar_issue"`, the integrator records `drill_planted`, and the morning
report has a `Drill:` line.

`runs/drill1220-gatefix5` (2026-12-21 00:47 → 02:22 KST) planted it at
`workload/fd/src/cli.rs:1592` and opened pull request 40 against
`crew-integration`. The gate on `f85cbee` read ERROR (`1 issue(s) in
machine-written files`, `new_reliability_rating: 3 GT 1 (ERROR)`); Tirion's fix
was accepted in round 1 at `0e96ea3`; the gate read OK on `0e96ea32732a`; the crew
merged pull request 40.

The SonarCloud side of that pull request is saved in
[`runs/drill1220-gatefix5/sonarqube/`](../runs/drill1220-gatefix5/sonarqube/). The
`SonarCloud Code Analysis` check run on the planted commit reports
`"conclusion":"failure"`, `"head_sha":"f85cbeef9d8003f6037c94c31696746bf4cbf77a"`
and `output.title` `"Quality Gate failed"`
([`checkrun_f85cbee.json`](../runs/drill1220-gatefix5/sonarqube/checkrun_f85cbee.json)).
The one issue the gate raised, `AaKUV3OQgDY9Fuzk6Dgd` (`rust:S1764`), is `CLOSED`
with resolution `FIXED`
([`issues_pr40_resolved.json`](../runs/drill1220-gatefix5/sonarqube/issues_pr40_resolved.json)).
The check run on the fix reports `"conclusion":"success"`,
`"head_sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0"` and
`output.title` `"Quality Gate passed"`
([`checkrun_0e96ea3.json`](../runs/drill1220-gatefix5/sonarqube/checkrun_0e96ea3.json)),
and the gate for pull request 40 after the fix read `OK` with `ignoredConditions`
`false` ([`gate_pr40.json`](../runs/drill1220-gatefix5/sonarqube/gate_pr40.json)).
One command prints the five events:

    jq -c 'select(.event=="drill_planted" or .event=="sonar_gate" or .event=="sonar_fix" or .event=="sonar_merged")' runs/drill1220-gatefix5/events.jsonl
    {"time":"2026-12-20T16:13:42.824Z","agent":"integrator","task":"drill","event":"drill_planted","detail":"planted rust:S1764 in workload/fd/src/cli.rs","target":"fd","file":"workload/fd/src/cli.rs","line":1592,"rule":"rust:S1764","commit":"f85cbeef9d8003f6037c94c31696746bf4cbf77a"}
    {"time":"2026-12-20T16:46:06.878Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"round 1: 1 issue(s) in machine-written files","target":"fd","pr":40,"sha":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","gate_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:fixing","result":"fixing","rounds":1,"gate_status":"ERROR","conditions":["new_reliability_rating: 3 GT 1 (ERROR)"],"crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"other_issues":[],"crew_count":1,"other_count":0}
    {"time":"2026-12-20T16:49:45.250Z","agent":"sonar","task":"sonar-fd","event":"sonar_fix","detail":"round 1: fixed 1 issue(s) in 1 file(s)","target":"fd","pr":40,"round":1,"parent":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"fix_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:1","result":"committed","commit":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","fixed_files":["src/cli.rs"],"judged_mutants":3,"exit_classification":"success"}
    {"time":"2026-12-20T17:22:00.892Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"quality gate OK on 0e96ea32732a; no open issues in machine-written files","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","gate_key":"0e96ea32732ac56de6aa4871e51db395d3d8beb0:ready","result":"ready","rounds":1,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-20T17:22:04.555Z","agent":"sonar","task":"sonar-fd","event":"sonar_merged","detail":"merged PR #40 after the quality gate passed","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","result":"merged"}

[`runs/README.md`](../runs/README.md) lists all five SonarQube drills and what each
one fixed.

