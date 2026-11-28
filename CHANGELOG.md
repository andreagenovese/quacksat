# Changelog

All notable changes to quacksat. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/) (pre-1.0: a minor version may
break things). Italian copy: [CHANGELOG.it.md](CHANGELOG.it.md).

quacksat has run on development Macs against real services, against a
real robotd (`--fake`, or the robot's socket forwarded) and with the
MuJoCo twin of the Microduck — never yet on a physical duck.

## [Unreleased]

### Changed

- **Pinned to microduck `daemon-v0.21.1`** (from `daemon-v0.14.4`; API
  34 → 61), the release quacknav is pinned to. Nothing changes for the
  satellite: the head's new `alpha` is left to robotd's own rate, and
  the state's new fields are not read. Tested live on a Mac against a
  `robotd --fake` at the tag and quacknav's `quack-navd` 0.3.0-rc3; the
  suite also passes against `daemon-v0.23.1`. Written up in
  `docs/study/microduck-ipc-and-packaging.md`.
- **The navigation lane is quack-nav's own client.** `nav_client.rs`
  keeps its interface (probe, catalog, a tool call, the explorer's
  question, one reconnect when the daemon restarts) and now runs on
  `quack-nav-client`, the client crate quacknav ships on its protocol
  crate: the wire is written once, in quacknav. The satellite says
  `nav.hello` first and logs the daemon's protocol version, and a skew
  with its own build; a daemon from before the hello still works. Tests
  against a fake daemon that restarts under the lane. The client crate
  comes from quacknav's main on GitHub at a fixed commit, so CI builds
  without a local checkout.

### Added

- **The voice turn's state on the Home Assistant device**: a `voice`
  sensor (`sensor.<node>_voice`) on its own retained topic
  `<base>/<node>/voice`, published as soon as it changes, with Assist's
  own words — `idle`, `listening`, `processing`, `responding` — on every
  backend: an automation (a wall panel coming to the front while you
  talk) follows the duck in `direct` and `agent` as it follows any
  satellite in Assist.
- **The satellite's name in the chat completions' `user` field**: `direct`
  sends `[direct] name` (new key; also the MQTT node when `[mqtt] node`
  is empty), the reference bridge the name of the duck that is speaking,
  so the agent behind the endpoint can tell the satellites apart.

## [0.1.0-rc2] - 2026-10-10

The duck's body in Home Assistant: the second release candidate. Its
status and known limits:
[docs/release-notes-v0.1.0-rc2.md](docs/release-notes-v0.1.0-rc2.md).

### Added

- **The body as a Home Assistant device, over MQTT** (ADR 0007).
  `[mqtt]`, opt-in, on every backend: quacksat publishes one discovery
  payload and Home Assistant builds the device — buttons for forward,
  turn left/right, stop, head to the center, one per skill, one per
  sound (disabled), one per place with the navigation; the head as three
  sliders; battery, health, mode, where, journey and last-answer
  sensors. Every command is one call of the tool table, with its clamps.
  A hand-rolled MQTT 3.1.1 client (QoS 0, last will, credentials
  mandatory). A `go_to` command takes a place by name, matched without
  case or article. Example sentence automations, Speech-to-Phrase
  sentences on the areas and a blueprint in `docs/home-assistant/`,
  Italian and English, tested against Home Assistant 2026.10 and
  Speech-to-Phrase 1.4.3 in containers, then end to end on a Home
  Assistant install in everyday use, without the duck: quacksat on a
  Mac, a real robotd `--fake`, "hey Daffy" → "papera cammina" → the
  automation → the walk → the spoken answer.

- **A guide to every mode without a duck**:
  `docs/try-without-a-duck.md` — a real robotd `--fake`, the laptop's
  microphone and speakers, and the config for `wyoming` (with `[mqtt]`),
  `agent` (the bridge's fake mode first) and `direct`.
- **A setup guide with screenshots** for Home Assistant:
  `docs/home-assistant/setup-guide.md` — the Wyoming satellite and the
  MQTT device configured together, step by step.

### Changed

- **One walk at a time, in the whole process.** `body::timed_move`
  refuses a walk while another is pumped, whoever asked, and
  `body::halt` ends the one in progress at its next tick; `robot.move`
  answers `stopped: true` with the seconds actually walked when it was
  cut short.

## [0.1.0-rc1] - 2026-10-03

The first release candidate: the voice satellite as five weeks of history
left it, packaged to install on the duck. Release notes:
[docs/release-notes-v0.1.0-rc1.md](docs/release-notes-v0.1.0-rc1.md).

### Added

- **The voice pipeline** (`quacksat-core`). Continuous capture through an
  `arecord` child on the duck's codec (the microphone's right channel,
  48 kHz resampled to 16 kHz mono; ADR 0003), an energy VAD with an
  adaptive noise floor segmenting the turns, half-duplex playback through
  one `aplay` child at a time, and 320 ms of pre-roll flushed on wake so
  the transcriber hears the first phoneme. The `capture_command` and
  `playback_program` hooks (a sox shim for macOS) run the whole pipeline
  off the robot.
- **A local wake word**: openWakeWord-style ONNX models (the shared mel
  and embedding feature models plus a wake head) on tract, the pure-Rust
  ONNX runtime — no C dependency. "Hey Daffy", quacksat's own phrase,
  trained with openWakeWord's pipeline and kept in the repository, is the
  default; any openWakeWord model drops in (`docs/custom-wake-word.md`).
  The detector is reset when listening resumes, and the microphone is
  gated while the wake acknowledgement sounds.
- **The duck stops listening to itself**: one microphone, no echo
  cancellation, a speaker beside it. After its own voice the satellite
  throws away a tail (`listen::TAIL_FRAMES`, ~320 ms, a laptop's number
  until it is measured on the board) and keeps the microphone open for at
  least three seconds; speech is waited out to its end. `direct` and
  `agent` share it; the `wyoming` path applies the same tail.
- **Three interchangeable backends** (ADR 0002), picked by `backend` in
  `/etc/robot/quacksat.toml`, plus `none` for bring-up (wake and chirp):
  - **`wyoming`**: a Home Assistant Assist satellite over the Wyoming
    protocol — STT, intents and TTS stay in Home Assistant's pipeline.
  - **`agent`**: audio and events over a WebSocket to a bridge running
    STT → LLM (tool calling) → TTS, on a neutral protocol
    (`docs/agent-protocol.md`, ADR 0004).
  - **`direct`**: self-contained — the duck calls three OpenAI-dialect
    endpoints itself (chat completions, transcriptions, speech), a cloud
    key or local servers, no bridge. Reasoning models' think blocks are
    stripped from what is spoken.
- **The reference bridge** (`bridge/`, Python): the agent protocol's
  server side, LLM/STT/TTS as OpenAI-dialect URL + key endpoints, robot
  tools behind an exhaustive allowlist, `--fake` to exercise the whole
  protocol with no AI services, a Dockerfile and a compose file.
  **Several ducks on one bridge**: each announces its `[agent] name`,
  wakes within a 250 ms window compete and the highest score answers.
- **Agent protocol v1.1** (2026-10-03): `say`, a sentence of the duck's
  own spoken by the bridge as an ordinary TTS clip, sent only between
  turns and only to a bridge that lists `say` in `session.ready`'s
  `features`; an older bridge never receives one.
- **MCP**: the bridge serves the satellite's tool catalog as an MCP
  server (Streamable HTTP, port 8766), its tools addressed per duck when
  several are connected; the `direct` backend serves its own
  (`[direct.mcp]`, port 8767, a bearer token mandatory), so an
  MCP-capable agent drives the body with no bridge.
- **Robot tools through robotd**, on the padd model: an unprivileged
  client of robotd's JSON-RPC socket that sends intents and requests and
  never touches the bus (`robot.move`, `robot.head`, `robot.look`,
  `robot.sound`, `robot.skill`, `robot.state`, `robot.get_frame`, …);
  robotd's deadman keeps the robot safe if the satellite stalls. Pinned
  to microduck `daemon-v0.14.4`: `robot.skill` enforces the skills the
  robot itself lists. One request lane (`robotd::Lane`) behind every
  backend dials again when robotd restarts, instead of leaving the tools
  "robot unreachable" (or, on the Home Assistant path, the duck mute)
  until the satellite restarts. `[gait]` trims for a walk that veers.
- **The thinking cue**: after `[thinking] delay_s` of waiting for an
  answer the head sways slowly, and resumes after tools that leave the
  body alone; at `timeout_s` a low tock says the duck gave up.
- **Navigation through quack-navd** (`[nav] socket`,
  `/run/quack-nav/nav.sock`). The map, the places, the planner, the
  explorer and the homecoming moved to a daemon of their own in the
  quacknav repository on 2026-09-22 (ADR 0006); the satellite probes its
  socket at startup and announces its tools (`robot.where_am_i`,
  `robot.remember_place`, `robot.go_to`, `robot.map_explore`, …) beside
  its own. Nothing listening is not an error: the duck answers but cannot
  be sent anywhere, and says so. The two repositories share no code.
- **What the duck says on its own** (`[announce]`, 2026-10-03): the
  satellite follows quack-navd's `robot.map_status` (every 2 s while
  something moves, every 10 s otherwise) and says, in a short fixed
  phrase in Italian or English, how a journey or an exploration it
  started ended ("Sono arrivata in cucina", "Mi sono fermata", "Ho
  esplorato per 10 minuti, la casa è mappata al 72 per cento") and why
  the duck walks when nobody asked (the homecoming's search, the
  relocalization before a journey). Between turns, each once: `direct`
  in its own voice, `agent` through the bridge's `say`.
- **The systemd unit**: an unprivileged `quacksat` account
  (`SupplementaryGroups=robot audio`), `After`/`Wants` robotd and
  quack-navd rather than requiring them, a resource fence (Nice 10,
  CPUWeight 50, MemoryHigh 192M, MemoryMax 256M) so the satellite never
  costs robotd its 50 Hz loop, and padd's hardening block. The logs
  carry no colour escapes when stderr is not a terminal (the journal).
- **The release**: `scripts/cross-build.sh` builds the board's binary
  with cargo-zigbuild (glibc floor 2.31, no Docker); `scripts/package.sh`
  packs `quacksat-<version>-aarch64-linux.tar.gz` with the unit, the
  account, the example config, the installer and a step-by-step
  `README-install.md` (and `.it.md`); `scripts/install-on-duck.sh`
  installs or upgrades over ssh, from the package or from a checkout,
  with `--dry-run`; it keeps an existing config and installs a new one
  0640 root:quacksat. The wake models are not packaged (openWakeWord
  publishes its pre-trained models under CC BY-NC-SA 4.0): the installer
  downloads them on the duck, each checked against its sha256. CI runs
  the tests and the cross-build on every push and attaches the package,
  the bare binary and their checksums to the release of a `v*` tag.

[Unreleased]: https://github.com/andreagenovese/quacksat/compare/v0.1.0-rc2...HEAD
[0.1.0-rc2]: https://github.com/andreagenovese/quacksat/compare/v0.1.0-rc1...v0.1.0-rc2
[0.1.0-rc1]: https://github.com/andreagenovese/quacksat/releases/tag/v0.1.0-rc1
