# Study: duck-ipc-proto surface, updaterd, restart order

Source: `pollen-robotics/microduck` @ clone of 2026-08-31 (workspace
v0.10.0, edition 2024, rust-version 1.89), re-read against
`daemon-v0.14.4` on 2026-09-23 — see "The 0.10 → 0.14 alignment" at the
end — and against `daemon-v0.21.1` on 2026-11-24, "The 0.14 → 0.21
alignment" after it, which is what the pin says today. Companion notes:
`microduck-client-pattern.md`, `microduck-speaker-path.md`,
`microduck-mic-path.md`.

## duck-ipc-proto

- One file (`src/lib.rs`, ~4800 lines). Deps deliberately just three:
  serde, serde_json, semver ("no http, no tar, no crypto, no tokio" — btd
  is part of the recovery path). Feature `test-support` adds
  `every_call()` for exhaustiveness tests, zero extra deps.
- **Not on crates.io**; consumers use path deps. Repo is public by
  decision (updater-design.md: "publish pollen-robotics/microduck",
  2026-08-26). External crates can depend via git.
- **How quacksat should depend on it**:
  ```toml
  duck-ipc-proto = { git = "https://github.com/pollen-robotics/microduck.git", tag = "daemon-v0.14.4" }
  ```
  Pin to a `daemon-v*` release tag (immutable), matching the release on
  the board; bump deliberately. `API_VERSION` (34) is informational — no
  daemon refuses on skew; what breaks is a moved param shape, which
  refuses itself by name. Set `rust-version = "1.89"`. Use the crate's
  `semver` re-export. Enable `test-support` in dev-deps only. Don't
  vendor types.
- Constants: `socket::ROBOT = /run/robotd.sock`, `socket::PAD`,
  `socket::TOF`, `socket::CONFIG`, `socket::UPDATER`; `JOINT_NAMES` (15);
  `identity_path()` → `/run/<service>/identity.json`.
- Envelope: `Request { id: Option<Id>, method, params }` (id absent =
  notification), `Response { id, result, error }`. Public path is
  `Request::call/notify/as_call/as_state`, `Response::ok/err/result_as`.
  Params types are `deny_unknown_fields`; results are not.
- Routing metadata worth reusing: `Call::method()`, `is_mutating()`,
  `destination() -> Option<(Service, Lane)>`. `Lane` =
  `Prompt | Slow | Operation | Stream`; every daemon serves one
  connection one request at a time → **open a separate connection per
  lane** (a `robot.subscribe` stream connection never carries requests).
- Identity helpers quacksat should use: `build_info!()`,
  `publish_identity` / `log_startup_identity!("quacksat")` → writes
  `/run/quacksat/identity.json` (harmless: reconciliation ignores units
  it didn't ship).
- Error codes: JSON-RPC spec codes plus app codes 1–14
  (`BUSY=1 … PERMISSION_DENIED=14`).

## robotd's served surface (dispatch, main.rs:2675–3010)

- Intents accepted as notification *or* request: `robot.move`, `.head`,
  `.pose`, `.mouth`, `.do` (held), `.sound` (wheee hold).
- Request-only: `robot.look` (head IK), `.stop`, `.enable` (toggle),
  `.init`, `.relax`, `.setMode`, `.mode`, `.shutdown`, `.theremin`,
  `.chorale`, `.subscribe`, `.health`, `.safeToRestart`, `.modelApi`,
  `.remoteSessionActive`, `hello`. Anything else →
  `METHOD_NOT_FOUND "<m> is not served by robotd"`.
- Refusal reasons are strings in `IntentResult.reason` (e.g. sound: "this
  robot has no voice…"; theremin: "no depth frames — is tofd running?").
- Notifications never get a reply; unparsable notifications silently
  dropped. `MAX_LINE = 64 KiB`. Many concurrent clients fine (task per
  connection). Lagging subscribers get gaps, never backpressure.
- No `maintenance.*` namespace exists; init/relax etc. sit in `robot.*`
  and are kept off remote transports by btd's routing table only.
- Design invariants (architecture.md / robotd-design.md): no broker, one
  socket per service; async with timeouts everywhere — "a closed or
  silent socket is a normal, expected answer"; robotd authoritative on
  safety; continuous intents = expiring last-writer-wins slots; bring-up
  FSM `Limp → Homing → Ready` — **robotd never moves the robot on its
  own**; health computed from atomics, never by asking the loop.

## updaterd — how quacksat survives updates

- Layout: `/opt/robot/daemon/releases/<ver>/`, `current` symlink
  (atomic rename), `golden` never pruned, `keep_previous = 1`. **No A/B**,
  no rollback outside `install_dir`. Signed (minisign) artifacts; hooks
  ship inside the signed tarball.
- `hooks/postinstall` writes (never deletes): rescue scripts, sound bank,
  the release's own sysusers and unit files (overwriting them — customize
  shipped units only via drop-ins `/etc/systemd/system/<unit>.d/`).
  Nothing enumerates or removes files it didn't ship → a hand-installed
  `quacksat.service` is never touched by apply/rollback/select/revert.
- **The one trap — orphan check** (`updater/src/orphan.rs`): any unit in
  `/etc/systemd/system` whose `Exec*=` resolves under
  `/opt/robot/daemon/current/` joins the managed set; a candidate release
  missing that binary refuses to apply (`WouldOrphanUnit`).
  → **quacksat's ExecStart must NOT live under current/**: use
  `/usr/local/bin/quacksat`.
- Don'ts: don't add quacksat to `on_apply.units` (a failed restart would
  roll back *their* update); don't put files in `releases/`; don't bake
  config into the unit (config file in `/etc/robot/`, state in
  `/var/lib/quacksat/`, both survive update and rollback).
- Optional future coupling: a separate `[component.quacksat]` in
  `/etc/robot/updater.toml` with its own `install_dir = /opt/quacksat`,
  source, and signing key reuses the whole signed-update engine without
  entangling with the daemon component. Not needed for v0.
- Install: idempotent `install-quacksat.sh` (it became
  `scripts/install-on-duck.sh`) writing binary, unit,
  sysusers (`/etc/sysusers.d/quacksat.conf`, not /usr/lib), config,
  state dir; `daemon-reload && enable --now`.

## Restart order / boot

- Update restart set = units the release ships ∪ `on_apply.units`, minus
  updaterd/btd. quacksat is in neither → **an update restarts robotd out
  from under quacksat and never restarts quacksat**. The client must
  treat a dropped `/run/robotd.sock` as normal: reconnect (or exit;
  `Restart=always RestartSec=5s`), **re-subscribe**, and assume latched
  state stale — a restarted robotd is `Limp`, `enabled = false`; the
  robot stays standing (Dynamixels hold last goal).
- Boot: no ordering between daemons beyond padd-after-robotd (advisory)
  and btd-after-bluetooth. quacksat: `After=robotd.service
  local-fs.target network-online.target`, `Wants=robotd.service
  network-online.target` (After, not Requires — a down robotd must not
  block quacksat from starting and retrying).
- Reconciliation (`updater/src/reconcile.rs`) iterates only shipped
  units — quacksat is invisible to it. Good.

## Resource reality (no formal budgets)

- No MemoryMax/CPUQuota/Nice anywhere; the real constraints: journald
  capped at 200 MB (per-tick logging evicts useful logs — log
  transitions only); `/var/log` is zram (lost on power cut); mediad's
  WebRTC path ≈ 25–40% of a core; software encode overheats the SoC.
  Keep quacksat's steady-state CPU modest; wake word inference budget
  matters.
- Hardening baseline: copy padd/tofd blocks; add `AF_INET AF_INET6`;
  **drop `MemoryDenyWriteExecute` if loading an ML runtime (ONNX/JIT)**.

## Alternative worth noting

Instead of playing audio itself, quacksat could drive `robot.sound` +
`robot.mouth` and let robotd be the voice — works only for duck noises
(closed enum), not TTS; see `microduck-speaker-path.md`.

## The 0.10 → 0.14 alignment (2026-09-23)

Upstream went from `daemon-v0.10.0` to `daemon-v0.14.4` in four releases:
412 commits, 229 files, +50k/−3.2k. Almost none of it is ours. The
themes: remote access (a robot belongs to a Hugging Face account,
`mediad` gains a WebRTC relay and TURN), the policy channel (gaits and
the duck detector come from the Hub, `/opt/robot/policies/current`,
outside the release), the head and pad IMUs, `robot.rebootMotors`, and
observability (`system.logs`, a "degraded" status, CPU throttling in the
health).

What actually reached the satellite, verified by compiling and running
the suite against the new tag:

- **No handshake problem.** `API_VERSION` 16 → 34, and the gate is gone
  upstream: no daemon refuses a call because the number differs. quacksat
  never sent `hello` anyway. Every params type we send is unchanged, and
  result types are not `deny_unknown_fields`, so the pre-bump build
  talked to a 0.14 robot as it was.
- **`RobotState` gained four fields** (`t_ns`, `imu`, `frames`,
  `skeleton` — API v24/v25, for a mapper pairing a frame with a pose).
  Deserialisation ignores them; only our exhaustive test fixture had to
  learn them.
- **`Skill` stopped being an enum** (`pub type Skill = String`, API v22):
  a robot's skills are `[[policy.skill]]` config now. So nothing on the
  wire refuses a typo any more, and the five names are no longer a safe
  assumption. quacksat asks `robot.skills` once at connect and uses the
  answer — the configured table plus the daemon's built-ins — both as the
  `robot.skill` enum announced to the agent and as the check before the
  call. `STOCK_SKILLS` is the fallback when the robot does not say (an
  older daemon answers METHOD_NOT_FOUND; an unreachable one says
  nothing). The list is read again whenever the lane comes back
  (`Robot::redial`, below): a robot that restarted under us may not have
  the same one.
- **`SubscribeResult`** lost `kick_left`/`kick_right`/`roulade` and
  gained `skills`. We never read them; the stream lane is still unused.

One thing the bump made impossible to leave alone: the request lane is
dialled again now. It is dropped on the first failed write, and every
update restarts robotd, so until this a single restart left every robot
tool answering "robot unreachable" until somebody restarted the
satellite too — and after 0.14 that also meant carrying a skill list
from before the update.

`robotd::Lane` is that lane: the connection, where it dials, and when it
last tried, in one place rather than one copy per backend. `redial()`
retries at most once every `RECONNECT_DELAY` and answers whether *this
call* brought the lane back, which is what a caller with something to
redo on the way up needs — `Robot` re-reads the skill list there. It is
called where the lane is about to be used, never on a timer: before a
tool executes, before a catalog is announced, and on the wyoming path at
the wake word, which is the only moment that lane carries anything (the
chirp, the thinking pose, the sad tock). That last one is worth stating
because its failure was invisible: HA's pipeline kept answering while
the duck sat mute and still, and the local wake ack covered for the
missing chirp. The `direct` backend builds its catalog per turn rather
than once at startup for the same family of reason.

Unchanged, and worth recording because it is what the padd pattern buys:
`robotd/src/sound.rs` is byte-identical, so is the aic3104 init and
robotd.service; the socket path and its permissions are the same;
pet-detect still opens capture the same way (it only added a sound
sentry that skips inference in a silent room); `mediad` does not touch
audio at all. ADR 0003 stands as written.

One thing to carry to December: the stock walk slot is now
`velstand.onnx`, with `stand = "none"` (velstand stands on its own). That
is the gait `[gait]` will be trimmed against, and the only numbers we
have for it are the twin's (gains 1.63/1.58, `yaw_max` 1.7 — see
`gait.rs`); the shipped config still corrects nothing, which is the right
default for a board nobody has measured yet.

## The 0.14 → 0.21 alignment (2026-11-24)

Upstream went from `daemon-v0.14.4` to `daemon-v0.21.1`: 663 commits,
`API_VERSION` 34 → 61, and `duck-ipc-proto` nearly doubled (+2.9k lines,
two new modules, `led` and `vetbook`). The pin follows quacknav's, which
moved to this tag on 2026-11-13: the two daemons sit on one board beside
one robotd, and one tag between them is one thing less to reason about.

What reached the satellite, by compiling and running the suite against
the new tag:

- **`HeadParams` gained `alpha`** (API v60): how fast the head glides to
  this one target, absent meaning robotd's shared `[control] head_alpha`.
  The two places that build a head target (`robot.head`, the thinking
  cue) send none, so the head moves as it did.
- **`RobotState`, `MoveState` and `SafetyState` gained fields again**
  (`velocities`, `currents_ma`, `impact_guard`, `laser`, `soccer`,
  `autonomous`, `hearing`; `source`; `picked_up`), every one with a
  default. The satellite reads none of them, and once more only the
  exhaustive test fixture broke. It is now the JSON a robotd sends, with
  the required fields alone, so the next release's fields do not reach it.
- Nothing else: the calls we send and the results we read are unchanged.

Live on the Mac the same day (`robotd --fake` built at the tag, the
`quack-navd` of quacknav 0.3.0-rc3, the `direct` backend driven over its
MCP endpoint): the robot listed its five skills, `robot.head`,
`robot.look`, `robot.state` and a timed `robot.move` answered, a skill
was refused by the robot ("the policy is not driving") and a name
outside its list before the wire; the navigation said hello at protocol
v5 and announced fifteen tools, which answered (a fake robot has no map,
and the daemon says so); robotd and quack-navd were each killed and
restarted under the satellite, and the next call found them again.

The suite also passes unchanged against `daemon-v0.23.1` (API 68), the
newest release that day; the pin stays with quacknav's until both move.
