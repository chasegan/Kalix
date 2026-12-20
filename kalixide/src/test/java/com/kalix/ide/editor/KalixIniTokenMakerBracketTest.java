package com.kalix.ide.editor;

import com.kalix.ide.components.KalixIniTextArea;
import com.kalix.ide.themes.EditorTheme;
import org.fife.ui.rsyntaxtextarea.RSyntaxUtilities;
import org.fife.ui.rsyntaxtextarea.Token;
import org.junit.jupiter.api.Test;

import java.awt.Point;
import java.util.ArrayList;
import java.util.List;
import javax.swing.text.Segment;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Round, square and curly brackets in values and continuation lines are {@code SEPARATOR}
 * tokens, the only ones RSyntaxTextArea's bracket matching considers; no other part of a
 * line is.
 */
class KalixIniTokenMakerBracketTest {

    private static final int S = Token.SEPARATOR;
    private static final int V = Token.LITERAL_STRING_DOUBLE_QUOTE;
    private static final int START = 100;

    private static List<Token> tokens(String line) {
        Segment segment = new Segment(line.toCharArray(), 0, line.length());
        Token token = new KalixIniTokenMaker().getTokenList(segment, Token.NULL, START);
        List<Token> tokens = new ArrayList<>();
        for (Token t = token; t != null && t.isPaintable(); t = t.getNextToken()) {
            tokens.add(t);
        }
        return tokens;
    }

    private static List<Integer> types(String line) {
        return tokens(line).stream().map(Token::getType).toList();
    }

    private static List<String> lexemes(String line) {
        return tokens(line).stream().map(Token::getLexeme).toList();
    }

    @Test
    void bracketPairsAreRoundSquareAndCurly() {
        assertEquals("()[]{}", new KalixIniTokenMaker().getBracketPairs());
    }

    @Test
    void csvMatchesNoBrackets() {
        assertEquals("", new KalixCsvTokenMaker(',', '"', true).getBracketPairs());
    }

    @Test
    void valueBracketsAreSeparators() {
        String line = "x = f(a)";
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V, S, V, S), types(line));
        assertEquals(List.of("x ", "=", " f", "(", "a", ")"), lexemes(line));
    }

    @Test
    void adjacentBracketsAreOneSeparatorEach() {
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V, S, S, V, S, S), types("x = ((1))"));
    }

    @Test
    void aValueOfOnlyBracketsIsAllSeparators() {
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, S, S), types("x =()"));
    }

    @Test
    void aBracketJustBeforeTheCommentIsASeparator() {
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V, S, Token.COMMENT_EOL), types("x = (# c"));
    }

    @Test
    void tokensKeepTheirDocumentOffsets() {
        assertContiguous("x = f(a) # c");
        assertContiguous("  (b) # c");
        assertContiguous("x =()");
        assertContiguous("x = (# c");
    }

    /** Each token starts where the one before it ended, from the line's document offset. */
    private static void assertContiguous(String line) {
        int offset = START;
        StringBuilder covered = new StringBuilder();
        for (Token t : tokens(line)) {
            assertEquals(offset, t.getOffset(), t.getLexeme());
            offset += t.length();
            covered.append(t.getLexeme());
        }
        assertEquals(line, covered.toString());
    }

    @Test
    void continuationBracketsAreSeparatorsUpToTheComment() {
        String line = "   (b)) # c)";
        assertEquals(List.of(V, S, V, S, S, V, Token.COMMENT_EOL), types(line));
        assertEquals(List.of("   ", "(", "b", ")", ")", " ", "# c)"), lexemes(line));
    }

    @Test
    void valueCommentBracketsAreNotSeparators() {
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V, Token.COMMENT_EOL), types("x = 1 # f(x)"));
    }

    @Test
    void squareAndCurlyBracketsInValuesAreSeparators() {
        int S = Token.SEPARATOR;
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V, S, V, S, V, S, V, S),
                types("y = x[-1, 0] + {a}"));
        assertEquals(List.of("y ", "=", " x", "[", "-1, 0", "]", " + ", "{", "a", "}"),
                lexemes("y = x[-1, 0] + {a}"));
    }

    @Test
    void textAreaMatchesALagInsideACall() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "x = f(q[-1, 0])\n";
        textArea.setText(text);
        assertEquals(text.indexOf(']'), matchAfter(textArea, "q["), "a square bracket pairs with its own kind");
        assertEquals(text.lastIndexOf(')'), matchAfter(textArea, "f("));
        assertEquals(text.indexOf('['), matchAfter(textArea, "0]"));
    }

    @Test
    void textAreaMatchesAProgramBlockAcrossLines() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "[node.a]\nd = {\n   a = (1);\n   a * 2\n   }\n";
        textArea.setText(text);
        assertEquals(text.lastIndexOf('}'), matchAfter(textArea, "d = {"));
        assertEquals(text.indexOf('{'), matchAfter(textArea, "   }"));
        assertEquals(-1, matchAfter(textArea, "["), "a header's brackets do not match");
    }

    @Test
    void bracketsOutsideValuesAreNotSeparators() {
        assertEquals(List.of(Token.RESERVED_WORD, Token.IDENTIFIER, Token.COMMENT_EOL), types("[node.a] (x) # (y)"));
        assertEquals(List.of(Token.COMMENT_EOL), types("# f(x)"));
        assertEquals(List.of(Token.ANNOTATION), types("#@aka = f(x)"));
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V), types("f(x) = 1"));
        assertEquals(List.of(Token.IDENTIFIER), types("f(x)"));
    }

    @Test
    void squareAndCurlyBracketsOutsideValuesAreNotSeparators() {
        assertEquals(List.of(Token.RESERVED_WORD, Token.IDENTIFIER, Token.COMMENT_EOL), types("[node.a] {x} # [y]"));
        assertEquals(List.of(Token.COMMENT_EOL), types("# [x] {y}"));
        assertEquals(List.of(Token.ANNOTATION), types("#@aka = {x[1]}"));
        assertEquals(List.of(Token.IDENTIFIER, Token.OPERATOR, V), types("a[1] = 2"));
        assertEquals(List.of(Token.IDENTIFIER), types("q[1]"));
    }

    @Test
    void textAreaMatchSkipsALaterHeadersBrackets() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "[node.a]\nx = q[-1\n[node.b]\ny = 1]\n";
        textArea.setText(text);
        assertEquals(text.lastIndexOf(']'), matchAfter(textArea, "q["));
    }

    /** The matching bracket's offset for a caret just after {@code before}, or -1. */
    private static int matchAfter(KalixIniTextArea textArea, String before) {
        return matchAt(textArea, textArea.getText().indexOf(before) + before.length());
    }

    /** The matching bracket's offset for a caret at {@code caret}, or -1. */
    private static int matchAt(KalixIniTextArea textArea, int caret) {
        textArea.setCaretPosition(caret);
        Point match = RSyntaxUtilities.getMatchingBracketPosition(textArea, null);
        return match.y;
    }

    @Test
    void textAreaMatchesBracketsAcrossContinuationLines() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "[node.a]\nx = f(a,\n   (b + 1))\n";
        textArea.setText(text);

        assertEquals(text.lastIndexOf(')'), matchAfter(textArea, "f("));
        assertEquals(text.lastIndexOf(')') - 1, matchAfter(textArea, "   ("));
        assertEquals(text.indexOf("f(") + 1, matchAfter(textArea, "1))"));
    }

    @Test
    void textAreaMatchesWithoutThePopup() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        assertTrue(textArea.isBracketMatchingEnabled());
        assertFalse(textArea.getShowMatchedBracketPopup());
    }

    @Test
    void textAreaBoxesBothBracketsWithoutAnimation() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        EditorTheme.apply(textArea, true);
        assertTrue(textArea.getPaintMatchedBracketPair(), "the bracket beside the caret is boxed too");
        assertFalse(textArea.getAnimateBracketMatching(), "the box appears at once, square-cornered");
    }

    @Test
    void textAreaMatchesTheBracketAfterTheCaret() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "x = f(a)\n";
        textArea.setText(text);
        assertEquals(text.indexOf(')'), matchAt(textArea, text.indexOf('(')));
    }

    @Test
    void textAreaMatchesNothingInCommentsOrAnnotations() {
        KalixIniTextArea textArea = new KalixIniTextArea();
        String text = "#@aka = (a)\n# (b)\ny = (1 # )\nz = (2)\n";
        textArea.setText(text);

        assertEquals(text.lastIndexOf(')'), matchAfter(textArea, "z = ("), "a value pair still matches");

        assertEquals(-1, matchAfter(textArea, "#@aka = ("));
        assertEquals(-1, matchAfter(textArea, "# ("));
        assertEquals(-1, matchAfter(textArea, "y = ("), "a value bracket does not match a comment's");
    }
}
