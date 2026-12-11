# Native clipboard consumption

Ordinary paste does not consume clipboard content.

Explicit consuming retrieval:

    catcopy-native --paste --once

Optional publication identity and MIME constraints are
validated before removing the selection entry.

Selection acquisition and removal are serialized with
ordinary publication and clearing operations.

The namespace removal is the consumption linearization
point. Only one competing consuming reader can claim
a particular publication.

The consuming reader retains its descriptor and streams
after releasing the selection mutation lock.

Consuming one representation releases the entire
selection publication, not just that representation.

## Delivery and security boundary

Consumption precedes delivery. Output failure, process
termination or destination failure after acquisition
does not restore the consumed publication.

This establishes exclusive consumption among cooperating
consuming readers, not exactly-once successful delivery.

Previously opened ordinary readers remain valid.
Concurrent ordinary readers may acquire the publication
before its namespace entry is removed.

Consumption is not secure erasure, access revocation or
a guarantee that content was never copied elsewhere.

Consuming a selection does not delete independent
Register history, exports or artifact publications.

Sensitive-content history exclusion remains a separate
publication policy requirement.

One-time retrieval requires no daemon or graphical
clipboard ownership.
