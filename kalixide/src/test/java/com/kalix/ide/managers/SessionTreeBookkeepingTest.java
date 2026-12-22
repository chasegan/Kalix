package com.kalix.ide.managers;

import org.junit.jupiter.api.Test;

import javax.swing.tree.DefaultMutableTreeNode;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;

class SessionTreeBookkeepingTest {

    @Test
    void removeClearsTheNodeAndTheStatusTogether() {
        SessionTreeBookkeeping<String> bookkeeping = new SessionTreeBookkeeping<>();
        DefaultMutableTreeNode node = new DefaultMutableTreeNode("a");
        bookkeeping.putNode("a", node);
        bookkeeping.putStatus("a", "running");
        bookkeeping.putNode("b", new DefaultMutableTreeNode("b"));
        bookkeeping.putStatus("b", "done");

        assertSame(node, bookkeeping.remove("a"));

        assertNull(bookkeeping.node("a"));
        assertNull(bookkeeping.status("a"));
        assertEquals("done", bookkeeping.status("b"));
        assertNull(bookkeeping.remove("a"), "a second removal finds nothing");
    }
}
