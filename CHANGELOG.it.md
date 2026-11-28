# Changelog

Tutte le modifiche rilevanti a quacksat. Il formato segue
[Keep a Changelog](https://keepachangelog.com/it-IT/1.1.0/); le versioni
seguono il [Semantic Versioning](https://semver.org/lang/it/) (prima della
1.0 una versione minore può rompere qualcosa). Copia inglese:
[CHANGELOG.md](CHANGELOG.md).

quacksat ha girato su Mac di sviluppo contro servizi reali, contro un
robotd vero (`--fake`, o il socket del robot inoltrato) e col gemello
MuJoCo del Microduck — mai ancora su un'anatra fisica.

## [Unreleased]

### Modificato

- **Pin su microduck `daemon-v0.21.1`** (da `daemon-v0.14.4`; API
  34 → 61), la release su cui è fissato quacknav. Per il satellite non
  cambia nulla: il nuovo `alpha` della testa è lasciato alla velocità di
  robotd, e i campi nuovi dello stato non vengono letti. Provato dal
  vivo su un Mac contro un `robotd --fake` al tag e il `quack-navd`
  0.3.0-rc3 di quacknav; la suite passa anche contro `daemon-v0.23.1`.
  Raccontato in `docs/study/microduck-ipc-and-packaging.md`.
- **La corsia della navigazione è il client di quack-nav.** `nav_client.rs`
  tiene la sua interfaccia (sonda, catalogo, una chiamata a un tool, la
  domanda dell'esploratore, una riconnessione quando il demone si
  riavvia) e ora gira su `quack-nav-client`, il crate client che quacknav
  distribuisce sul suo crate di protocollo: il filo è scritto una volta
  sola, in quacknav. Il satellite manda per primo `nav.hello` e registra
  la versione del protocollo del demone, e una differenza con la propria
  build; un demone di prima dell'hello funziona ancora. Test contro un
  finto demone che si riavvia sotto la corsia. Il crate client viene dal
  main di quacknav su GitHub a un commit fisso, così la CI compila senza
  una copia locale.

### Aggiunto

- **Lo stato del turno vocale sul dispositivo Home Assistant**: un
  sensore `voice` (`sensor.<node>_voice`) su un topic retained tutto
  suo, `<base>/<node>/voice`, pubblicato appena cambia, con le parole di
  Assist — `idle`, `listening`, `processing`, `responding` — con ogni
  backend: un'automazione (un pannello a parete che viene davanti mentre
  parli) segue la papera in `direct` e `agent` come segue qualsiasi
  satellite in Assist.
- **Il nome del satellite nel campo `user` delle chat completions**:
  `direct` manda `[direct] name` (chiave nuova; anche il nodo MQTT quando
  `[mqtt] node` è vuoto), il bridge di riferimento il nome della papera
  che parla, così l'agente dietro l'endpoint distingue i satelliti.

## [0.1.0-rc2] - 2026-10-10

Il corpo della papera in Home Assistant: la seconda release candidate.
Stato e limiti noti:
[docs/release-notes-v0.1.0-rc2.it.md](docs/release-notes-v0.1.0-rc2.it.md).

### Aggiunto

- **Il corpo come dispositivo di Home Assistant, via MQTT** (ADR 0007).
  `[mqtt]`, opzionale, su ogni backend: quacksat pubblica un payload di
  discovery e Home Assistant costruisce il dispositivo — pulsanti per
  avanti, gira a sinistra/destra, stop, testa al centro, uno per skill,
  uno per suono (disattivati), uno per posto con la navigazione; la
  testa come tre cursori; sensori di batteria, salute, modo, dove,
  viaggio e ultima risposta. Ogni comando è una chiamata della tabella
  dei tool, con i suoi limiti. Un client MQTT 3.1.1 scritto a mano (QoS
  0, last will, credenziali obbligatorie). Un comando `go_to` riceve un
  posto per nome, confrontato senza maiuscole né articolo. Automazioni a
  frase d'esempio, frasi di Speech-to-Phrase sulle aree e un blueprint in
  `docs/home-assistant/`, in italiano e in inglese, provati su Home
  Assistant 2026.10 e Speech-to-Phrase 1.4.3 in container, poi da capo
  a fondo su un'installazione di Home Assistant in uso ogni giorno,
  senza la papera: quacksat su un Mac, un robotd `--fake` vero, "hey
  Daffy" → "papera cammina" → l'automazione → la camminata → la
  risposta detta a voce.
- **Una guida a ogni modalità senza la papera**:
  `docs/try-without-a-duck.it.md` — un robotd `--fake` vero, microfono e
  altoparlanti del portatile, e la configurazione per `wyoming` (con
  `[mqtt]`), `agent` (prima la modalità finta del bridge) e `direct`.
- **Una guida con le schermate** per Home Assistant:
  `docs/home-assistant/setup-guide.it.md` — il satellite Wyoming e il
  dispositivo MQTT configurati insieme, passo per passo.

### Modificato

- **Una camminata alla volta, in tutto il processo.** `body::timed_move`
  rifiuta una camminata mentre un'altra viene pompata, chiunque
  l'abbia chiesta, e `body::halt` ferma quella in corso al tick
  successivo; `robot.move` risponde `stopped: true` con i secondi
  davvero camminati quando è stata interrotta.

## [0.1.0-rc1] - 2026-10-03

La prima release candidate: il satellite vocale come l'hanno lasciato
cinque settimane di storia, impacchettato per installarsi sull'anatra.
Note di rilascio:
[docs/release-notes-v0.1.0-rc1.it.md](docs/release-notes-v0.1.0-rc1.it.md).

### Aggiunto

- **La pipeline vocale** (`quacksat-core`). Cattura continua tramite un
  figlio `arecord` sul codec dell'anatra (il canale destro del microfono,
  48 kHz ricampionati a 16 kHz mono; ADR 0003), un VAD a energia con
  soglia di rumore adattiva che segmenta i turni, riproduzione
  half-duplex con un solo figlio `aplay` alla volta, e 320 ms di pre-roll
  inviati al risveglio perché il trascrittore senta il primo fonema. Gli
  agganci `capture_command` e `playback_program` (uno shim sox per macOS)
  fanno girare tutta la pipeline fuori dal robot.
- **Una wake word locale**: modelli ONNX alla openWakeWord (i modelli di
  feature mel ed embedding condivisi più una testa di risveglio) su
  tract, il runtime ONNX in puro Rust — nessuna dipendenza C. «Hey
  Daffy», la frase di quacksat, addestrata con la pipeline di openWakeWord
  e tenuta nel repository, è il default; qualunque modello openWakeWord
  si aggiunge così com'è (`docs/custom-wake-word.it.md`). Il rilevatore
  si azzera quando l'ascolto riprende, e il microfono è escluso mentre
  suona la conferma del risveglio.
- **L'anatra smette di ascoltare sé stessa**: un microfono, niente
  cancellazione d'eco, un altoparlante accanto. Dopo la propria voce il
  satellite butta una coda (`listen::TAIL_FRAMES`, ~320 ms, un numero da
  portatile finché non si misura sulla scheda) e tiene il microfono
  aperto almeno tre secondi; il parlato si aspetta fino alla fine.
  `direct` e `agent` la condividono; il percorso `wyoming` applica la
  stessa coda.
- **Tre backend intercambiabili** (ADR 0002), scelti da `backend` in
  `/etc/robot/quacksat.toml`, più `none` per il bring-up (risveglio e
  cinguettio):
  - **`wyoming`**: un satellite di Home Assistant Assist sul protocollo
    Wyoming — STT, intenti e TTS restano nella pipeline di Home
    Assistant.
  - **`agent`**: audio ed eventi su un WebSocket verso un bridge che fa
    STT → LLM (tool calling) → TTS, con un protocollo neutro
    (`docs/agent-protocol.it.md`, ADR 0004).
  - **`direct`**: autosufficiente — l'anatra chiama da sé tre endpoint in
    dialetto OpenAI (chat completions, trascrizioni, sintesi), una
    chiave cloud o server locali, nessun bridge. I blocchi di
    ragionamento dei modelli che li producono non vengono pronunciati.
- **Il bridge di riferimento** (`bridge/`, Python): il lato server del
  protocollo agent, LLM/STT/TTS come endpoint URL + chiave in dialetto
  OpenAI, i tool del robot dietro una allowlist esaustiva, `--fake` per
  esercitare tutto il protocollo senza servizi AI, un Dockerfile e un
  file compose. **Più anatre su un bridge**: ciascuna annuncia il suo
  `[agent] name`, i risvegli entro una finestra di 250 ms competono e
  risponde il punteggio più alto.
- **Protocollo agent v1.1** (2026-10-03): `say`, una frase dell'anatra
  pronunciata dal bridge come una normale clip TTS, mandata solo tra un
  turno e l'altro e solo a un bridge che elenca `say` nelle `features`
  di `session.ready`; un bridge più vecchio non ne riceve mai.
- **MCP**: il bridge offre il catalogo dei tool del satellite come
  server MCP (Streamable HTTP, porta 8766), coi tool indirizzati per
  anatra quando ne sono collegate più d'una; il backend `direct` offre il
  suo (`[direct.mcp]`, porta 8767, token bearer obbligatorio), così un
  agente che parla MCP guida il corpo senza bridge.
- **I tool del robot attraverso robotd**, sul modello di padd: un client
  non privilegiato del socket JSON-RPC di robotd che manda intenti e
  richieste e non tocca mai il bus (`robot.move`, `robot.head`,
  `robot.look`, `robot.sound`, `robot.skill`, `robot.state`,
  `robot.get_frame`, …); il deadman di robotd tiene il robot al sicuro
  se il satellite si blocca. Fissato a microduck `daemon-v0.14.4`:
  `robot.skill` fa rispettare le skill che il robot stesso elenca. Una
  sola corsia di richieste (`robotd::Lane`) dietro ogni backend si
  ricollega quando robotd riparte, invece di lasciare i tool «robot
  unreachable» (o, sul percorso Home Assistant, l'anatra muta) fino al
  riavvio del satellite. Correzioni `[gait]` per un passo che devia.
- **Il segnale di pensiero**: dopo `[thinking] delay_s` di attesa della
  risposta la testa ondeggia piano, e riprende dopo i tool che lasciano
  stare il corpo; a `timeout_s` un tock basso dice che l'anatra ha
  rinunciato.
- **La navigazione attraverso quack-navd** (`[nav] socket`,
  `/run/quack-nav/nav.sock`). La mappa, i luoghi, il pianificatore,
  l'esploratore e il ritorno a casa sono passati a un demone proprio nel
  repository quacknav il 2026-09-22 (ADR 0006); il satellite sonda il suo
  socket all'avvio e annuncia i suoi tool (`robot.where_am_i`,
  `robot.remember_place`, `robot.go_to`, `robot.map_explore`, …) accanto
  ai propri. Nessuno in ascolto non è un errore: l'anatra risponde ma non
  si può mandare da nessuna parte, e lo dice. I due repository non
  condividono codice.
- **Cosa dice l'anatra da sola** (`[announce]`, 2026-10-03): il satellite
  segue `robot.map_status` di quack-navd (ogni 2 s mentre qualcosa si
  muove, ogni 10 s altrimenti) e dice, con una breve frase fissa in
  italiano o in inglese, com'è finito un viaggio o un'esplorazione che ha
  avviato («Sono arrivata in cucina», «Mi sono fermata», «Ho esplorato
  per 10 minuti, la casa è mappata al 72 per cento») e perché l'anatra
  cammina quando nessuno gliel'ha chiesto (la ricerca del ritorno a casa,
  la rilocalizzazione prima di un viaggio). Tra un turno e l'altro, una
  volta ciascuna: `direct` con la sua voce, `agent` col `say` del bridge.
- **La unit systemd**: un account `quacksat` non privilegiato
  (`SupplementaryGroups=robot audio`), `After`/`Wants` su robotd e
  quack-navd invece di richiederli, un recinto di risorse (Nice 10,
  CPUWeight 50, MemoryHigh 192M, MemoryMax 256M) perché il satellite non
  costi mai a robotd il suo ciclo a 50 Hz, e il blocco di hardening di
  padd. I log non portano codici colore quando stderr non è un terminale
  (il journal).
- **La release**: `scripts/cross-build.sh` compila il binario della
  scheda con cargo-zigbuild (soglia glibc 2.31, senza Docker);
  `scripts/package.sh` impacchetta `quacksat-<versione>-aarch64-linux.tar.gz`
  con la unit, l'account, la config d'esempio, l'installer e un
  `README-install.md` passo per passo (e `.it.md`);
  `scripts/install-on-duck.sh` installa o aggiorna via ssh, dal pacchetto
  o da una copia del repository, con `--dry-run`; tiene una config
  esistente e ne installa una nuova 0640 root:quacksat. I modelli della
  wake word non sono nel pacchetto (openWakeWord pubblica i suoi modelli
  pre-addestrati sotto CC BY-NC-SA 4.0): l'installer li scarica
  sull'anatra, ciascuno verificato col suo sha256. La CI esegue i test e
  la cross-build a ogni push e allega il pacchetto, il binario nudo e i
  loro checksum alla release di un tag `v*`.

[Unreleased]: https://github.com/andreagenovese/quacksat/compare/v0.1.0-rc2...HEAD
[0.1.0-rc2]: https://github.com/andreagenovese/quacksat/compare/v0.1.0-rc1...v0.1.0-rc2
[0.1.0-rc1]: https://github.com/andreagenovese/quacksat/releases/tag/v0.1.0-rc1
