# CatCopy data exchange domains

## Permanent architectural contract

CatCopy provides shared native data exchange primitives.
Sharing implementation does not imply sharing semantics,
retention policy, authorization or event subscriptions.

### User clipboard

User clipboard selections represent deliberate clipboard
operations. ClipboardBytes and user-facing history loggers
observe this domain.

Clipboard history must remain independently accessible.
History retention must be configurable, support sensitive
content exclusion and permit independent clearing.

### Application messaging

Internal application messages must not replace user
clipboard selections, generate user clipboard history
entries or appear as user clipboard changes.

Future Exec message ports must use distinct messaging
interfaces and event subscriptions.

Message retention and authorization are independent of
clipboard history policy.

### Artifact exchange

Independent publications and artifact transfers do not
implicitly modify user clipboard selections or history.

An explicit clipboard operation may make artifact content
available to the user clipboard.

### Interoperability

Preserve existing ClipboardBytes and history logger
functionality throughout migration.

Existing graphical clipboard history databases must not
be discarded or silently rewritten.

Optional graphical adapters synchronize user clipboard
selections without introducing graphical dependencies
into the native CatCopy core.

Inspect actual integration implementations before migration.
Prevent synchronization loops and duplicate history events.

### Engineering requirements

Feature parity is the minimum acceptance requirement.
Sensible usability and architectural improvements are
encouraged.

No mandatory resident service, unnecessary polling or
graphical-session dependency in the native core.
