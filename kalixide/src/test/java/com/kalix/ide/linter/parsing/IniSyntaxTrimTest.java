package com.kalix.ide.linter.parsing;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** The parser trims as the engine's Rust {@code str::trim} does: the Unicode White_Space set. */
class IniSyntaxTrimTest {

    @Test
    void noBreakSpacesAreTrimmedAndOtherControlsAreNot() {
        assertEquals("key", IniSyntax.trim("  key  \t"));
        assertEquals("\u001Ckey", IniSyntax.trim("\u001Ckey "), "U+001C is not White_Space");
        assertEquals("", IniSyntax.trim("　\u0085"));
    }

    @Test
    void keysValuesAndHeadersAreTrimmedOfNoBreakSpaces() {
        INIModelParser.ParsedModel model = INIModelParser.parse(
            "[ node.a ]\ntype = gauge \n\n[data]\nrain = rain.csv\n");
        INIModelParser.NodeSection node = model.getNodes().get("a");
        assertEquals("a", node.getNodeName().written());
        assertEquals("gauge", node.getProperties().get("type").getValue());
        assertEquals("rain.csv", model.getInputFileAliases().get("rain"));
    }
}
