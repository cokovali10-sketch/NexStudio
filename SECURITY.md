# Reporting a vulnerability

Please **do not** open a public issue for security problems (e.g. malformed
glTF/project files crashing the editor, or unsafe FFI behaviour).

Instead, use GitHub's private vulnerability reporting:

Repository → **Security** tab → **Report a vulnerability**

(or open a minimal private issue mentioning that it is a security report,
without exploit details).

Please include:

- What you ran and on which platform (OS, GPU/driver, Rust version).
- The file or script that triggers the problem, if you can share it.
- Expected vs. actual behaviour (crash, panic, corruption, …).

We will acknowledge the report and work on a fix before any public disclosure.
