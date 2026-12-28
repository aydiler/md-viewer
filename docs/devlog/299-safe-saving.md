# Feature: Saving loses nothing

**Status:** 🚧 In Progress
**Branch:** `feature/safe-saving`
**Date:** 2026-12-28

## Summary

Four faults in how files are saved, and the tests saving lacked. 24 mistakes planted one at a time in the saving code showed the gaps: the suite missed 14 of them.

## Features

- [x] Tests for the 14 mistakes the suite missed
- [ ] The "Link" button of a mention keeps the note's permissions
- [ ] A full disk leaves no temporary file behind
- [ ] A read-only file is not overwritten
- [ ] A file that changed on disk is overwritten only after a question
