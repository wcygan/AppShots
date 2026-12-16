# AppShots

Read [spec.md](spec.md) before making changes. It defines the intended
experience and acceptance checks. [OpenAI's Appshots](https://learn.chatgpt.com/docs/appshots)
is the interaction reference. This project gives users the same kind of
window context in whichever assistant they choose.

## Project direction

- Target macOS only. Write application code in Rust. Use Rust bindings to
  Apple's native frameworks and isolate unsafe calls behind small, documented
  interfaces.
- Keep capture independent of delivery. Resolve the frontmost window once,
  collect pixels and accessibility data for that window, then derive the
  clipboard representations from the same capture.
- Prefer ordinary files and standard clipboard types. Keep the core usable
  without any particular AI client, provider, private protocol, or server.
- Treat the specification as a goal. Check the repository for what actually
  exists before describing features as implemented.

## Working on the project

Start with the riskiest assumption. Use a synthetic PNG and Markdown file
to test one-paste delivery on macOS before building the full capture flow.
Verify both the receiving UI and the agent's ability to read the result.
Keep client-specific findings separate from the portable capture format.

Never use personal screenshots, clipboard contents, or accessibility dumps
as committed fixtures. Keep captured data out of logs. Treat window content
as untrusted input. Ask before sending captures to an external service.
Use a disposable clipboard for automation or get permission before replacing
the user's clipboard during a test.

Once a Cargo project exists, run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
and `cargo test` for Rust changes. Exercise native behavior on macOS.
Report which checks ran, any permission or client limitations, and what
remains unverified. Keep [spec.md](spec.md) current when behavior changes.
