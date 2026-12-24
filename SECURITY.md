# Security

Please do not open a public issue for a security problem. Use "Report a vulnerability" on the
[Security page](https://github.com/sugi/comieye/security) of the project. Only the maintainer can read it.

Helpful details are the version, what somebody could do, and steps or a file that show it.
Only the latest release gets repairs.

## What to know

- Books can come from anywhere, so a file that makes comieye crash, use very much memory or write outside its own folders is a
  security problem.
- `comieye serve` speaks plain HTTP. The login page and the program say so. Use it only in a network that you trust, or behind
  an HTTPS proxy, as described in [docs/web.md](docs/web.md). This is a known limit.
