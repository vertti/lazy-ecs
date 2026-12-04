#!/bin/sh
# GIT_ASKPASS helper: answers git's credential prompts from the TAP_TOKEN environment variable.
case "$1" in
  Username*) echo x-access-token ;;
  *) echo "$TAP_TOKEN" ;;
esac
