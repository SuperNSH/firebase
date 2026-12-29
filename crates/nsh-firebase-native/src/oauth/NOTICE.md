# nsh-oauth2

This folder is a modified copy of the session code of [`nsh-oauth2`](https://github.com/native-shell/nsh-oauth2) at `f27f541f`, under the Apache License 2.0 in [`LICENSE-APACHE`](LICENSE-APACHE).

Changed here: the TSX module and the web branch are gone, the desktop code has its own file, the types are private to this crate, iOS waits for the page before to close and for the app to be active again, and Android starts the browser without looking for one first. The rest of the repository is MIT.
