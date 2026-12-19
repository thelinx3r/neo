# Security

NeoSet runs on your own computer and never connects to a network. The parts that read files you did not
make yourself are the picture loaders, the NeoDAG file reader and the PhotoCraft plug-in exporter, which
runs each new plug-in in a sandboxed WebAssembly interpreter before writing it.

## Reporting a vulnerability

Please report it privately: on GitHub, open the repository's **Security** tab and choose **Report a
vulnerability**. Describe what you found and how to reproduce it. Please do not open a public issue for
a vulnerability before it is fixed.

## Packages

The RPM packages and the repository at <https://thelinx3r.github.io/neo/rpm/> are signed with the key
in [`packaging/rpm/RPM-GPG-KEY-neoset`](packaging/rpm/RPM-GPG-KEY-neoset), fingerprint
`57FC FA8A 4A1A E568 8FF2 3587 AD49 2904 1FF6 9592`. A package signed with any other key did not come
from this project.
