#!/bin/sh
# Coverage quality gate: fails unless production code has 100% function, line, region and
# branch coverage. Test files are excluded by name only; there are no coverage suppressions.
#
# cargo-llvm-cov has thresholds for functions, lines and regions but not for branches, so the
# gate reads all four "missed" columns of the TOTAL row instead:
#   TOTAL regions missed cover functions missed executed lines missed cover branches missed cover
set -eu

summary=$(cargo llvm-cov --branch --summary-only --ignore-filename-regex '(/tests\.rs|/tests/|/test_support\.rs)$')
printf '%s\n' "$summary"

printf '%s\n' "$summary" | awk '
    $1 == "TOTAL" {
        found = 1
        missed = $3 != 0 || $6 != 0 || $9 != 0 || $12 != 0
        report = sprintf("%s regions, %s functions, %s lines and %s branches not covered", $3, $6, $9, $12)
    }
    END {
        if (found != 1) {
            print "\ncoverage gate failed: no TOTAL row in the coverage summary"
            exit 1
        }
        if (missed == 1) {
            print "\ncoverage gate failed: " report
            exit 1
        }
        print "\ncoverage gate passed: 100% functions, lines, regions and branches"
    }
'
