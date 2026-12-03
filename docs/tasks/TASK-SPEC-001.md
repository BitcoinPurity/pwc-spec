# TASK-SPEC-001: Draft of MOBILE v0.2.0 with local channels

## Goal

Revise PWC-TRANSPORT-MOBILE-001 to v0.2.0, so that a Client on a phone reaches the wallet on the same phone without a relay: the link channel, the Android service channel and local pairing, as decided in `input/requirements.md`.

## Check first

`pwc-testkit/check_family.py specs` fails once the v0.1.0 file is removed, until the new file exists and the script names it.

## Work

- `specs/PWC-Transport-Mobile-v0.2.0-EN.md` replaces `specs/PWC-Transport-Mobile-v0.1.0-EN.md`. Sections 3, 4, 4.1, 4.2, 4.3 and 5 keep their numbers.
- `pwc-testkit/check_family.py`: the file name of MOBILE.
- `README.md`: the link and version of MOBILE.

## Done when

`pwc-testkit/check_family.py specs` reports a consistent family, and the Specification Owner has reviewed the decisions and the open questions of the draft's Appendix A.
