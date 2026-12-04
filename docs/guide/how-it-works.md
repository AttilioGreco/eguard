# How it works

eguard is a thin bridge between Polkit and an egui dialog. It runs two nearly independent halves that communicate over channels.

## The two halves

```
┌──────────────────────────────┐        ┌──────────────────────────────┐
│  Polkit side (agent.rs)      │        │  GUI side (app.rs)           │
│                              │        │                              │
│  zbus-polkit-agent           │        │  eframe::run_native         │
│  polkit_agent_instance()     │        │  single dialog window        │
│  PolkitAgentSession          │        │  prompts, submits, cancels   │
│  on a dedicated thread +     │        │                              │
│  its own Tokio runtime       │        │                              │
└──────────┬───────────────────┘        └──────────▲───────────────────┘
           │                                       │
           │  UiRequest (unbounded mpsc)           │
           └───────────────────────────────────────┘
                       agent → UI

                          ResponderMap
           ┌───────────────────────────────────────┐
           │  HashMap<cookie, oneshot::Sender>     │
           │  UI → agent (password / cancel)       │
           └───────────────────────────────────────┘
```

- **`agent.rs`** spawns a dedicated OS thread (`"eguard-polkit"`), builds a small multi-threaded Tokio runtime (`worker_threads = 2`), and runs the `zbus-polkit-agent` loop there. This keeps D-Bus work off the GUI thread entirely.
- **`main.rs`** waits for an authentication request and runs an eframe window on the main thread. **`app.rs`** draws the rounded card over a transparent window, drains `UiRequest` values while the dialog is open, and replies through `oneshot` senders keyed by the Polkit cookie.

The two sides share nothing except the channels and a `Config` behind an `Arc<RwLock<Config>>` (so both sides see config reloads, including changes to `max_attempts` and localized strings).

## Registration

On startup, `agent::spawn` builds a polkit agent instance:

```rust
polkit_agent_instance(
    move || Agent::new(ui, responses, config),
    authenticate,
    cancel_authentication,
)
```

and connects it to the system bus at:

```
/org/eguard/PolicyKit1/AuthenticationAgent
```

`connect` returns once the agent is registered as the session agent for the caller's session. From that point on, Polkit routes authorization requests to eguard.

If `connect` fails (e.g. another agent is registered), the error is printed to stderr and the thread exits; the request channel closes and the process exits.

## The authentication flow

When something asks Polkit for an action that requires authentication, Polkit calls eguard's `authenticate` callback. Step by step:

1. **`authenticate`** receives the action ID, message, details, cookie, and a list of candidate identities.
2. eguard takes the **first Unix user identity** and opens a `PolkitAgentSession` for it.
3. It reads the current config (`max_attempts`, localized `Text`) under the shared lock.
4. It sends **`UiRequest::Begin { info }`** to the GUI. The GUI opens a window and shows a "waiting" state.
5. A **cancellation `oneshot`** is registered in the `cancellations` map keyed by cookie.
6. **`run_session`** drives the polkit session in a loop:
   - It `select!`s between the session's next message and the cancellation signal (cancellation is `biased`, so it wins ties).
   - `SessionMessage::Request` → a password prompt. eguard registers a `oneshot` responder in the `ResponderMap` and sends **`UiRequest::Prompt`** to the GUI.
   - `SessionMessage::Info` / `::Error` → forwarded as **`UiRequest::Notice`**.
   - `SessionMessage::Complete` → the attempt finished.
7. The GUI collects the password and sends **`UiResponse::Password(...)`** (or **`UiResponse::Cancel`**) back through the `oneshot`.
8. On `Password`, eguard calls `session.response(...)`. On `Cancel`, it returns `PolkitError::Cancelled`.
9. When the session completes:
   - **success** → `UiRequest::Close { success: true }`, GUI closes the window.
   - **failure** → if `attempts < max_attempts`, `session.restart()` and loop again with a retry notice; otherwise `Close { success: false }` and `PolkitError::Failed`.

## Cancellation

Authentication can be cancelled in these ways.

eguard implements `org.freedesktop.PolicyKit1.AuthenticationAgent` itself. Its D-Bus methods take `&self`, so zbus can dispatch `CancelAuthentication` while `BeginAuthentication` is still waiting for the user. The previous `zbus-polkit-agent` implementation used `&mut self`, serializing the calls and leaving the dialog open until authentication returned.

| Trigger | Path |
|---------|------|
| User clicks **Cancel** | GUI sends `UiResponse::Cancel` → `run_session` returns `PolkitError::Cancelled` |
| User presses **Esc** (if `behavior.close_on_escape`) | Same as Cancel |
| Window is closed | GUI sends `UiResponse::Cancel` |
| A new request arrives | GUI cancels the previous dialog before opening the new one |
| Polkit itself cancels (`cancel_authentication`) | `cancellations[cookie].send(())` → `select!` branch in `run_session` fires |

In every case the agent sends a final `UiRequest::Close { success: false, error }` so the GUI reliably tears down the dialog, and the responder map entry is removed so nothing leaks.

`UiRequest::Close` is also idempotent from the GUI's perspective: it only acts if the cookie matches the current dialog, so late messages from a previous authentication can't close a newer one.

## Config hot-reload

Both halves read the same `Arc<RwLock<Config>>`:

- The config watcher checks the file modification time every second, including when no dialog is open. If the file changed and parses successfully, it replaces the shared config. An open dialog reads the new appearance and applies changed window settings where the window system supports them.
- The **agent** side (`agent.rs`) reads the shared config at the start of each `authenticate` call, so a reload between two authentications affects the next one (attempt limit, localized strings).

A parse error is logged and the previous config stays in effect — editing the file never breaks a running dialog.

## Why a separate thread and runtime?

eframe runs the native window loop on the main thread. The agent uses a dedicated Tokio runtime for D-Bus dispatch and Polkit session handling.
