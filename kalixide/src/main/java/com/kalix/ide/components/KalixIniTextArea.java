package com.kalix.ide.components;

import com.kalix.ide.editor.KalixIniFoldParser;
import org.fife.ui.rsyntaxtextarea.AbstractTokenMakerFactory;
import org.fife.ui.rsyntaxtextarea.RSyntaxTextArea;
import org.fife.ui.rsyntaxtextarea.RSyntaxTextAreaUI;
import org.fife.ui.rsyntaxtextarea.TokenMakerFactory;
import org.fife.ui.rsyntaxtextarea.folding.FoldParserManager;
import org.fife.ui.rtextarea.RTextAreaUI;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.swing.JComponent;
import java.awt.Color;
import java.awt.Graphics;
import java.awt.Rectangle;

/**
 * Text area pre-configured for Kalix INI file editing.
 *
 * Extends KalixTextArea to inherit monospace font configuration and
 * screen-aware font metrics, then adds INI-specific features:
 * <ul>
 *   <li>Custom Kalix INI syntax highlighting with line continuation support, coloured
 *       from the effective syntax palette by the editor theme</li>
 *   <li>Code folding of regions, sections and multi-line values
 *       ({@link KalixIniFoldParser}), mark occurrences, and other editing features</li>
 * </ul>
 *
 * @see KalixTextArea for base configuration
 * @see KalixPlainTextArea for plain text display
 */
public class KalixIniTextArea extends KalixTextArea {

    private static final Logger logger = LoggerFactory.getLogger(KalixIniTextArea.class);

    /** Syntax style identifier for Kalix INI format. */
    public static final String SYNTAX_STYLE_KALIX_INI = "text/kalixini";

    static {
        registerCustomTokenMaker();
        FoldParserManager.get().addFoldParserMapping(SYNTAX_STYLE_KALIX_INI, new KalixIniFoldParser());
    }

    /**
     * Creates a KalixIniTextArea with default dimensions.
     */
    public KalixIniTextArea() {
        this(20, 60);
    }

    /**
     * Creates a KalixIniTextArea with specified dimensions.
     *
     * @param rows number of visible rows
     * @param cols number of visible columns
     */
    public KalixIniTextArea(int rows, int cols) {
        super(rows, cols);
        initializeIni();
    }

    /**
     * Creates a KalixIniTextArea configured for read-only display.
     * Useful for diff views and preview panels.
     *
     * @param rows number of visible rows
     * @param cols number of visible columns
     * @return a new read-only KalixIniTextArea instance
     */
    public static KalixIniTextArea createReadOnly(int rows, int cols) {
        KalixIniTextArea textArea = new KalixIniTextArea(rows, cols);
        textArea.setEditable(false);
        return textArea;
    }

    @Override
    protected boolean hasSyntaxPalette() {
        return true;
    }

    /**
     * Initializes INI-specific settings.
     */
    private void initializeIni() {
        // Set Kalix INI syntax highlighting
        setSyntaxEditingStyle(SYNTAX_STYLE_KALIX_INI);

        // Enable editing features
        setMarkOccurrences(true);
        setMarkOccurrencesDelay(300);
        setHighlightCurrentLine(true);
        setCodeFoldingEnabled(true);
        setBracketMatchingEnabled(true);
        // Both brackets of the pair, boxed at once with square corners (the animated box is
        // rounded, and its last frames could leave pixels behind)
        setPaintMatchedBracketPair(true);
        setAnimateBracketMatching(false);
        // No popup of the matched bracket's line when it is off screen
        setShowMatchedBracketPopup(false);
    }

    @Override
    protected RTextAreaUI createRTextAreaUI() {
        return new BracketBoxUI(this);
    }

    /**
     * Paints the matched-bracket box inside the bracket's bounds. The library strokes a
     * one-pixel border centred on those bounds, so at 2x scaling half of its top edge lies
     * one device pixel above them. When the caret moves along the line the library repaints
     * only the bounds, and that row of pixels is left behind. Filling one-pixel strips keeps
     * every painted pixel inside the bounds. The library's animated, rounded box is not
     * drawn, since animation is off.
     */
    static final class BracketBoxUI extends RSyntaxTextAreaUI {

        BracketBoxUI(JComponent textArea) {
            super(textArea);
        }

        @Override
        protected void paintMatchedBracketImpl(Graphics g, RSyntaxTextArea textArea, Rectangle r) {
            Color fill = textArea.getMatchedBracketBGColor();
            if (fill != null) {
                g.setColor(fill);
                g.fillRect(r.x, r.y, r.width, r.height);
            }
            g.setColor(textArea.getMatchedBracketBorderColor());
            g.fillRect(r.x, r.y, r.width, 1);
            g.fillRect(r.x, r.y + r.height - 1, r.width, 1);
            g.fillRect(r.x, r.y + 1, 1, r.height - 2);
            g.fillRect(r.x + r.width - 1, r.y + 1, 1, r.height - 2);
        }
    }

    /**
     * Sets the text and folds it at once. The library rebuilds folds from a timer
     * after each edit, which would leave a document just opened unfolded for a
     * second. The old document's folds are dropped first so none of their state
     * carries over by a coincidence of position.
     */
    @Override
    public void setText(String text) {
        getFoldManager().clear();
        super.setText(text);
        getFoldManager().reparse();
    }

    /**
     * Registers the custom TokenMaker for Kalix INI syntax.
     */
    private static void registerCustomTokenMaker() {
        try {
            AbstractTokenMakerFactory factory = (AbstractTokenMakerFactory) TokenMakerFactory.getDefaultInstance();
            factory.putMapping(SYNTAX_STYLE_KALIX_INI, "com.kalix.ide.editor.KalixIniTokenMaker");
        } catch (Exception e) {
            logger.error("Failed to register custom Kalix INI TokenMaker", e);
        }
    }
}
