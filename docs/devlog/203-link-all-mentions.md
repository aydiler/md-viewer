# Feature: Link all mentions in a note

**Status:** ✅ Complete
**Branch:** `feature/link-all-mentions`
**Date:** 2026-12-04

## Summary

The Link button of an unlinked mention (devlog 199) turned only the note's first mention into a wikilink, so a note naming the document several times needed several clicks and rescans. A note with more than one mention now also shows "All N", which links every mention in it with one write.

## Features

- [x] The scan keeps every mention of a note (`mentions_in`, at most `MENTION_LINKS_MAX` = 100), not only the first
- [x] "All N" beside "Link" when a note has more than one; one click writes them all
- [x] One write: every name is checked first, and one that changed refuses the whole write (the error bar and a rescan, as for one)
- [x] Mentions in code, links, HTML and front matter are left alone, as before

## Key Discoveries

### Write from the start, not from the end

Replacing ranges from last to first keeps earlier offsets valid, but copying the text between sorted ranges into a new string does the same in one pass and makes the stale and overlap checks part of the walk.

## Architecture

- `backlinks.rs`: `first_mention` became `mentions_in(content, pattern, limit)`; `Backlink::others` holds the later mentions; `link_mentions(content, &[MentionLink])` (sorted, overlaps refused, each name checked) with `link_mention` its one-range case (tests only); `write_mention_link` and `BacklinksState::link_mention` take a list; `BacklinkAction::Link(PathBuf, Vec<MentionLink>)`.
- `rows_list`: "All N" is put left of "Link", sized to its text.

## Testing

- `every_mention_becomes_a_wikilink_at_once` (order-free, a stale name refuses all, overlaps refused), `link_all_links_every_mention_in_a_note` (code mention skipped, the note moves to "Linked from" with three links), `mentions_are_capped`.
- Mutants caught: the sort, the stale check, the overlap check, the cap, and the row not keeping its later mentions.
- Xvfb: a note with three prose mentions and one in code showed "All 3"; a click wrote three wikilinks (`[[roadmap|Roadmap]]` for the capitalised one), left the code alone, and the note moved to "Linked from (3)".

## Future Improvements

- A long note name can still run under the buttons.
