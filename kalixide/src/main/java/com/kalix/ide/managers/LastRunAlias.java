package com.kalix.ide.managers;

import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunRegistry;

/**
 * The node under "Last run" in the Run Manager's source tree: an alias for whichever run
 * is Last. It is its own type so that code tells the alias from the run by type and not
 * by name. A new alias replaces it each time Last changes.
 *
 * @param run the run that was Last when this alias was made
 */
public record LastRunAlias(Run run) {

    /**
     * The run a source-tree node stands for: the run itself, the run behind an alias, or
     * {@code null} for any other node.
     */
    public static Run runBehind(Object userObject) {
        if (userObject instanceof Run run) {
            return run;
        }
        return userObject instanceof LastRunAlias alias ? alias.run() : null;
    }

    @Override
    public String toString() {
        return RunRegistry.RESERVED_NAME;
    }
}
