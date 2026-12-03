# TASK-SPEC-002: Bring the document family in line with MOBILE v0.2.0

Starts after the draft of TASK-SPEC-001 is approved.

## Goal

Every document that describes or cites MOBILE agrees with v0.2.0.

## Work

- Registry (`pwc-schema/gen_registry.py`, then the generated `specs/PWC-Registry` and `pwc-schema/pwc-registry` files): the URI scheme `pwc-mobile`, the protocol identifier `pwc-mobile/1`, the link parameter `pwc_event`, the notifications `mobile.paired` and `mobile.pairingRejected`, the Android intent action and AIDL interface names.
- Conformance: tests M-11 to M-24 in the classes P-MOBILE and C-MOBILE, or in new classes for the local channels.
- Security: threat T-18, the MOBILE column of the properties table, item 9 of the audit checklist.
- Overview, Client Guide, UX Guidelines: the description of MOBILE and the version they cite.
- Core §15: the description of MOBILE.
- A schema for `pwc-mobile:` pairing messages, if the test kit is to check them.

## To decide first

Whether each changed document gets a new version and file name (Governance §4.2), or is edited in place while the family is a review draft.

## Done when

`pwc-testkit/check_family.py specs`, `pwc-schema/check_schema.py` and `pwc-testkit/run_vectors.py` pass, and no document cites MOBILE v0.1.0.
