# Sessions & login

This page explains how a client goes from a raw TCP connection to a bound
session in the world.

## Connection lifecycle

1. **TCP accept.** `mud-gateway` accepts the socket, mints a `SessionId`,
   and registers the session with the tenant's router before anything else
   can address it.
2. **Telnet negotiation.** `mud-net`'s `Negotiator` (RFC 1143 Q-method)
   opens with `DO NAWS`, `DO TTYPE`, `WILL EOR`, `WILL CHARSET`, and refuses
   other options the client asks for with `WONT`/`DONT`. While a password or
   confirmation is being read, the gateway offers `WILL ECHO` so the client
   stops echoing, and sends `WONT ECHO` afterwards to restore local echo.
3. **Login FSM.** The gateway forwards each input line to the session's
   `mud-session::SessionFsm`, which runs in `mud-engine`'s session module
   on the world side. The FSM reaches accounts only through the injected
   `LoginBackend` port (backed by `mud-account`/`mud-db`).
4. **Puppet selection.** Once the player has logged in or registered, the
   session lists the account's puppets and accepts `play <name>`,
   `play <number>`, or `new <name>`.
5. **In-world hand-off.** Entering a puppet yields `Terminal::Bound`. The
   driver stops feeding input to the FSM and sends it to the command
   pipeline instead (see [Engine & the tick loop](engine.md)).

## The login FSM

`SessionFsm` (`mud-session/src/fsm.rs`) starts every connection in `Anon`
and reaches the world only through `PuppetSelect` → `AwaitingEnter` →
`Terminal::Bound`. Some details:

- Login and register failures return to `Anon`. `LoginRejected`, a backend
  fault, a mismatched registration confirmation, or a taken username all
  send the session back to the start of the FSM so the player can retry.
- An unknown user and a bad password look the same on the wire. Both map to
  the same `LoginFailed` message, so a failed login never confirms whether a
  username exists.
- `AwaitingAuth`, `AwaitingRegister`, `AwaitingCreate`, and
  `AwaitingEnter` are the states where an effect is in flight. The session
  driver never performs `LoginBackend` I/O (authenticate, register, create
  puppet, resolve puppet) itself: it hands the effect to the tenant's World
  loop, which runs it in a spawned task and feeds the result back when it
  finishes. Ticks and other sessions keep running meanwhile. Up to 8 lines
  the session sends in the meantime are held and handled in order once the
  result arrives, so a client's autologin burst (name, password, character,
  first command) works. At most 4 password checks run at once across the
  whole process.
- Login attempts are limited per source address. The gateway puts the
  client's IP on the session's connect frame, and the driver checks it
  against a 5-per-minute leaky bucket before each authenticate or register
  effect. IPv6 addresses share a bucket per /64. A refused attempt never
  reaches the backend: the FSM returns to `Anon` with "Too many login
  attempts. Try again later." This limit is separate from `mud-net`'s
  per-session command limit.
- Creating a puppet enters it immediately. A successful `new <name>`
  passes through `PuppetSelect` internally on its way to `AwaitingEnter`,
  but the player never sees this: the puppet is created and entered in one
  step, with no extra prompt.

```mermaid
stateDiagram-v2
    [*] --> Anon
    Anon --> LoginPassword: login &lt;name&gt;
    Anon --> RegisterPassword: register &lt;name&gt;
    Anon --> Closed: quit

    LoginPassword --> AwaitingAuth: password line
    AwaitingAuth --> PuppetSelect: Authenticated
    AwaitingAuth --> Anon: LoginRejected / BackendError / RateLimited

    RegisterPassword --> RegisterConfirm: password line
    RegisterConfirm --> AwaitingRegister: confirmation matches
    RegisterConfirm --> Anon: confirmation mismatch

    AwaitingRegister --> PuppetSelect: Registered
    AwaitingRegister --> Anon: RegisterRejected / BackendError / RateLimited

    PuppetSelect --> AwaitingEnter: play &lt;name|#&gt;
    PuppetSelect --> AwaitingCreate: new &lt;name&gt;
    PuppetSelect --> Closed: quit

    AwaitingCreate --> AwaitingEnter: PuppetCreated
    AwaitingCreate --> PuppetSelect: BackendError

    AwaitingEnter --> Bound: Entered
    AwaitingEnter --> PuppetSelect: BackendError

    Closed --> [*]
    Bound --> [*]
```

`quit` closes the connection (`Terminal::Closed`) from `Anon` or
`PuppetSelect`. It is not recognized while a password or confirmation is
being read, because those states treat the next line as secret input, not
a command.

## See also

- [Architecture overview](index.md)
- [Engine & the tick loop](engine.md): what happens to input once a
  session is bound to a puppet in the world.
