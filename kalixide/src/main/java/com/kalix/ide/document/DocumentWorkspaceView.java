package com.kalix.ide.document;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * The {@link WorkspaceView} backed by the open documents.
 *
 * <p>A thin adapter: {@link KalixDocument} already <em>is</em> a {@link OpenModel},
 * so this only forwards the document set and folds the three
 * {@link DocumentManager} events (opened / closed / active-changed) and a change of the
 * {@link ProjectFolder} into the single "something changed" signal auxiliary windows care
 * about. The project folder counts because labels are worked out against it.</p>
 */
public class DocumentWorkspaceView implements WorkspaceView {

    private final DocumentManager documentManager;
    private final ProjectFolder projectFolder;
    private final List<Runnable> listeners = new ArrayList<>();

    public DocumentWorkspaceView(DocumentManager documentManager, ProjectFolder projectFolder) {
        this.documentManager = documentManager;
        this.projectFolder = projectFolder;
        projectFolder.addChangeListener(this::fireChanged);
        documentManager.addDocumentOpenedListener(doc -> fireChanged());
        documentManager.addDocumentClosedListener(doc -> fireChanged());
        documentManager.addActiveDocumentChangeListener(doc -> fireChanged());
    }

    @Override
    public List<? extends OpenModel> openModels() {
        // Model documents only: auxiliary windows (the Optimiser's model selector,
        // future Run Manager listings) must never see a text/data tab as a model.
        List<KalixDocument> models = new ArrayList<>();
        for (KalixDocument document : documentManager.getDocuments()) {
            if (document.isModel()) {
                models.add(document);
            }
        }
        return models;
    }

    @Override
    public OpenModel activeModel() {
        KalixDocument active = documentManager.getActiveDocument();
        return active != null && active.isModel() ? active : null;
    }

    @Override
    public File projectRoot() {
        return projectFolder.get();
    }

    @Override
    public void addChangeListener(Runnable listener) {
        if (listener != null) {
            listeners.add(listener);
        }
    }

    private void fireChanged() {
        for (Runnable listener : listeners) {
            listener.run();
        }
    }
}
