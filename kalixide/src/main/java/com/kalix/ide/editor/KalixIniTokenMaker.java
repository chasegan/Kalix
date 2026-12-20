package com.kalix.ide.editor;

import com.kalix.ide.linter.parsing.IniSyntax;

import java.nio.CharBuffer;
import javax.swing.text.Segment;
import org.fife.ui.rsyntaxtextarea.AbstractTokenMaker;
import org.fife.ui.rsyntaxtextarea.Token;
import org.fife.ui.rsyntaxtextarea.TokenMap;
import org.fife.ui.rsyntaxtextarea.TokenTypes;

/**
 * TokenMaker for INI format with line continuation support.
 *
 * Line continuation is determined by checking if the current line starts with whitespace.
 *
 * <p>Round, square and curly brackets in values and continuation lines are
 * {@code SEPARATOR} tokens, the only type RSyntaxTextArea's bracket matching considers;
 * brackets in headers, keys, comments and annotations never match.
 */
public class KalixIniTokenMaker extends AbstractTokenMaker {

    /** Matched bracket pairs, each opening character followed by its closing one. */
    private static final String BRACKET_PAIRS = "()[]{}";

    @Override
    public String getBracketPairs() {
        return BRACKET_PAIRS;
    }

    @Override
    public TokenMap getWordsToHighlight() {
        return new TokenMap();
    }

    @Override
    public Token getTokenList(Segment text, int initialTokenType, int startOffset) {
        resetTokenList();

        if (text == null || text.count == 0) {
            addNullToken();
            return firstToken;
        }

        char[] array = text.array;
        int offset = text.offset;
        int end = offset + text.count;

        // An annotation line (#@ at column zero, ADR-0010 §2) is a comment the IDE
        // reads, so it gets its own token type and colour; any other prefix is a
        // plain comment, and shows as one.
        if (IniSyntax.isAnnotationLine(CharBuffer.wrap(array, offset, end - offset))) {
            addToken(text, offset, end - 1, Token.ANNOTATION, startOffset);
            addNullToken();
            return firstToken;
        }

        // Check if this line starts with whitespace (continuation line)
        if (offset < end && Character.isWhitespace(array[offset]) &&
            array[offset] != '\n' && array[offset] != '\r') {
            // This line starts with whitespace - it's a continuation line
            return handleContinuationLine(text, array, offset, end, startOffset);
        }

        // Check if line starts with '[' for section header
        int firstNonWhitespace = offset;
        while (firstNonWhitespace < end && Character.isWhitespace(array[firstNonWhitespace])) {
            firstNonWhitespace++;
        }

        if (firstNonWhitespace < end && array[firstNonWhitespace] == '[') {
            // Handle section header
            handleSectionHeader(text, array, offset, end, firstNonWhitespace, startOffset);
        } else {
            // Find comment position first (comments take precedence)
            int commentPos = findCommentStart(array, offset, end);

            // Look for equals sign, but only before any comment
            int searchEnd = (commentPos >= offset) ? commentPos : end;
            int equalsPos = -1;
            for (int i = offset; i < searchEnd; i++) {
                if (array[i] == '=') {
                    equalsPos = i;
                    break;
                }
            }

            if (equalsPos >= offset) {
                // Found equals sign before any comment - this is a key-value pair
                handleKeyValuePairWithComment(text, array, offset, end, equalsPos, commentPos, startOffset);
            } else {
                // No equals sign (or equals is after comment) - handle as regular line with potential comment
                handleLineWithComment(text, array, offset, end, commentPos, startOffset);
            }
        }

        addNullToken();
        return firstToken;
    }

    private Token handleContinuationLine(Segment text, char[] array, int offset, int end, int startOffset) {
        // Look for comments in the continuation line
        int commentStart = findCommentStart(array, offset, end);

        if (commentStart >= offset) {
            // Continuation line has comment
            if (commentStart > offset) {
                // Add continuation part
                addValueTokens(text, offset, commentStart - 1, startOffset);
            }
            // Add comment part
            addToken(text, commentStart, end - 1, Token.COMMENT_EOL,
                    startOffset + (commentStart - offset));
        } else {
            // Entire line is continuation
            addValueTokens(text, offset, end - 1, startOffset);
        }

        addNullToken();
        return firstToken;
    }

    @Override
    public int getLastTokenTypeOnLine(Segment text, int initialTokenType) {
        // This method tells RSyntaxTextArea what state to pass to the next line
        // For line continuation, we don't need to maintain state between lines
        // because each line is processed independently based on whether it starts with whitespace

        return TokenTypes.NULL;
    }

    private void handleSectionHeader(Segment text, char[] array, int offset, int end,
                                   int firstNonWhitespace, int startOffset) {
        int closeBracket = -1;
        for (int i = firstNonWhitespace + 1; i < end; i++) {
            if (array[i] == ']') {
                closeBracket = i;
                break;
            }
        }

        if (closeBracket > firstNonWhitespace) {
            if (firstNonWhitespace > offset) {
                addToken(text, offset, firstNonWhitespace - 1, Token.WHITESPACE, startOffset);
            }
            addToken(text, firstNonWhitespace, closeBracket, Token.RESERVED_WORD,
                    startOffset + (firstNonWhitespace - offset));

            int afterBracket = closeBracket + 1;
            if (afterBracket < end) {
                handleRemainingTextWithComments(text, array, afterBracket, end, startOffset);
            }
        } else {
            addToken(text, offset, end - 1, Token.IDENTIFIER, startOffset);
        }
    }

    private void handleRemainingTextWithComments(Segment text, char[] array, int start, int end,
                                               int startOffset) {
        int commentStart = findCommentStart(array, start, end);

        if (commentStart >= start) {
            if (commentStart > start) {
                addToken(text, start, commentStart - 1, Token.IDENTIFIER,
                        startOffset + (start - text.offset));
            }
            addToken(text, commentStart, end - 1, Token.COMMENT_EOL,
                    startOffset + (commentStart - text.offset));
        } else {
            addToken(text, start, end - 1, Token.IDENTIFIER,
                    startOffset + (start - text.offset));
        }
    }

    /**
     * Finds the start position of a comment (#) in the given range, per
     * {@link IniSyntax}: a '#' inside double quotes is not a comment.
     * @return comment start position, or -1 if no comment found
     */
    private int findCommentStart(char[] array, int start, int end) {
        return IniSyntax.commentStart(CharBuffer.wrap(array), start, end);
    }

    /**
     * Handle a key-value pair with potential inline comment.
     * Format: key = value # comment
     */
    private void handleKeyValuePairWithComment(Segment text, char[] array, int offset, int end,
                                                int equalsPos, int commentPos, int startOffset) {
        // Add key part (everything before =)
        if (equalsPos > offset) {
            addToken(text, offset, equalsPos - 1, Token.IDENTIFIER, startOffset);
        }

        // Add equals sign
        addToken(text, equalsPos, equalsPos, Token.OPERATOR,
                startOffset + (equalsPos - offset));

        // Handle value part (between = and comment, or = and end)
        int valueStart = equalsPos + 1;
        int valueEnd = (commentPos >= valueStart) ? commentPos - 1 : end - 1;

        if (valueStart <= valueEnd) {
            addValueTokens(text, valueStart, valueEnd, startOffset + (valueStart - offset));
        }

        // Add comment part if present
        if (commentPos >= valueStart) {
            addToken(text, commentPos, end - 1, Token.COMMENT_EOL,
                    startOffset + (commentPos - offset));
        }
    }

    /**
     * Adds value text {@code array[start..end]} (inclusive) as value tokens, with each
     * bracket character its own {@code SEPARATOR} token so that it can match.
     * {@code startOffset} is the document offset of {@code start}.
     */
    private void addValueTokens(Segment text, int start, int end, int startOffset) {
        char[] array = text.array;
        int runStart = start;
        for (int i = start; i <= end; i++) {
            if (BRACKET_PAIRS.indexOf(array[i]) < 0) {
                continue;
            }
            if (i > runStart) {
                addToken(text, runStart, i - 1, Token.LITERAL_STRING_DOUBLE_QUOTE,
                        startOffset + (runStart - start));
            }
            addToken(text, i, i, Token.SEPARATOR, startOffset + (i - start));
            runStart = i + 1;
        }
        if (runStart <= end) {
            addToken(text, runStart, end, Token.LITERAL_STRING_DOUBLE_QUOTE,
                    startOffset + (runStart - start));
        }
    }

    /**
     * Handle a regular line (no key-value pair) with potential inline comment.
     * Format: some text # comment
     */
    private void handleLineWithComment(Segment text, char[] array, int offset, int end,
                                        int commentPos, int startOffset) {
        if (commentPos >= offset) {
            // Line has a comment - split into text and comment
            if (commentPos > offset) {
                // Add text before comment
                addToken(text, offset, commentPos - 1, Token.IDENTIFIER, startOffset);
            }
            // Add comment part
            addToken(text, commentPos, end - 1, Token.COMMENT_EOL,
                    startOffset + (commentPos - offset));
        } else {
            // No comment - entire line is regular text
            addToken(text, offset, end - 1, Token.IDENTIFIER, startOffset);
        }
    }
}