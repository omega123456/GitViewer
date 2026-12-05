### Features
- Go to file (F2) searches an index kept by the backend. It stays responsive in large repositories and picks up files as they change on disk.
- File search and the sidebar filters accept wildcards: `*` matches any run of characters and `?` matches one character. A pattern with a `/` matches folder names, such as `src/*.tsx`.
- In Go to file, a trailing `/` after a folder name lists the files in that folder.

### Improvements
- In Go to file, a file whose name contains the typed text now ranks above files that only match its letters scattered through the name.
- The Go to file palette keeps a fixed width instead of animating its size while you type.

See release assets for the platform installers and updater packages.
