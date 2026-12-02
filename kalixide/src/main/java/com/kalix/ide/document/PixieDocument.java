package com.kalix.ide.document;

import com.kalix.ide.dataview.PixieDataPanel;
import com.kalix.ide.dataview.PixieDataSession;
import com.kalix.ide.dataview.PixieVizView;

import java.awt.Component;
import java.io.File;

/**
 * A Pixie file ({@code .pxy}). The file is binary and has no text form, so the document
 * has no editable text: its view is the decoded table with the plot mount above it.
 * Everything is decoded once into memory, gated before the decode.
 *
 * <p>The document is read-only. Its editor buffer never holds the file's bytes, and an
 * empty editable buffer over a real file is one Save All from truncating it.
 */
public class PixieDocument extends KalixDocument {

    private final PixieDataSession session;
    private final PixieDataPanel dataPanel;
    private final PixieVizView vizView;

    public PixieDocument(File file) {
        super(DocumentKind.DATA);
        if (file == null) {
            throw new IllegalArgumentException("Pixie documents need a backing file");
        }
        setFile(file);
        this.session = new PixieDataSession(file);
        this.dataPanel = new PixieDataPanel(session);
        this.vizView = new PixieVizView(dataPanel, session);
    }

    /** The contextual view: the plot mount above the decoded table. */
    @Override
    public Component getContextView() {
        return vizView;
    }

    @Override
    public boolean isEditable() {
        return false;
    }

    /** The file's bytes changed (an external write): re-decode. */
    @Override
    public void refreshDataViewFromDisk() {
        session.reloadFromDisk();
    }

    @Override
    public void dispose() {
        super.dispose();
        session.dispose();
    }

    /** This document's session — package-private, for tests. */
    PixieDataSession getSession() {
        return session;
    }
}
