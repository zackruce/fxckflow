# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `1.1.x` (`main`) | Yes |

## Security & Privacy Guarantees

- **Local-first & BYO API key:** Audio transcription runs offline via `whisper.cpp` or directly against your own Gemini API key — no FxckFlow cloud relay or account required.
- **Accessibility safety:** Floating dictation controls automatically hide on banking, password, and sensitive input fields (verified by Rust policy unit tests).

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, submit a private report via the repository's **Security -> Advisories -> Report a vulnerability** tab on GitHub (`zackruce/fxckflow`).
