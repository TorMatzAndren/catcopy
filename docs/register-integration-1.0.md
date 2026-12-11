# CatCopy and Jarri Clipboard Register

## Authority

Jarri Register remains the authoritative persistent
clipboard history and provenance infrastructure.

Canonical production storage:
    /var/jarri/clipboard-register

Canonical deployed interface:
    /opt/jarri/tools/clipboard-register/clipboard_register.py

CatCopy must not introduce a competing persistent
clipboard history database.

## Existing components

ClipboardBytes originated as a Windows C# application.
The existing Linux application uses Python and PyQt6.

Its proven acquisition, classification, presentation
and Register integration behavior must be preserved.

Modernization is welcome when justified by improved
functionality, reliability or measured efficiency.

WS1 TypeScript/React Register panels and ClipboardBytes
presentation will eventually migrate to native Rust WS2.
That migration is outside the present CatCopy milestone.

The archived experimental WS2 clipboard database must
not be activated, deleted or silently migrated.

## Native integration

CatCopy owns native transient selections, representation
storage, streaming transfer and selection notifications.

Register owns persistent observation identity, historical
content identity, content deduplication, provenance,
timestamps and historical statistics.

Repeated intentional copies remain separate observations,
even when their SHA-256 content identities are identical.

Startup inspection is not a new clipboard observation.

Kernel notifications are state invalidations, not a
complete or durable historical event stream.

An eventual Register integration must retain eligible
publication evidence before asynchronous observation can
lose it through subsequent selection replacement.

Sensitive clipboard content must support exclusion from
history. Internal application messages and independent
artifact publications must not enter clipboard history.

Native CatCopy must remain operational without Register,
graphical services or mandatory resident processes.

## Metadata boundary

Native selection inspection exposes stored byte counts,
media declarations, publication identity and integrity
metadata without reading entire payload representations.

Stored digests are not evidence of fresh independent
verification.

Media declarations are not content classification.

ClipboardBytes retains its deterministic semantic
classification role, including source language detection,
Codex handoffs and repository provenance.

Referenced file sizes and serialized URI-list byte counts
are distinct quantities and must not be conflated.

## Migration

No production application or database is modified by
establishing the native metadata interface.

Future Register integration must be qualified against
isolated storage and synthetic evidence before production
migration.

## Identity-bound retrieval

Consumers may inspect a selection and subsequently
request its exact publication identity:

    catcopy-native --paste --id PUBLICATION_ID

The request opens one validated selection snapshot.
Identity validation and content retrieval operate
on the same retained descriptor.

If the current publication does not match, retrieval
fails before payload output.

Once a matching snapshot has been acquired, subsequent
replacement or clearing does not invalidate its reader.

Content digest equality is not publication identity
equality. Intentional identical copies remain distinct.

This operation prevents metadata/payload misassociation.
It does not retain historical publications and is not
a substitute for publication-time Register retention.

Identity validation is independent of fresh content
integrity verification.
