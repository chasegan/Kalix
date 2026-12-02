package com.kalix.ide.components;

import org.junit.jupiter.api.Test;

import javax.swing.JMenuItem;

import static org.junit.jupiter.api.Assertions.assertNotSame;

/** Tests that the seasonal mask button keeps the menu it owns in the current theme. */
class SeasonalMaskButtonTest {

    @Test
    void themeSwitchRestylesTheMenuAndItsItems() {
        SeasonalMaskButton button = new SeasonalMaskButton(mode -> { }, 16, null);
        JMenuItem all = (JMenuItem) button.menuForTests().getComponent(0);
        Object menuUi = button.menuForTests().getUI();
        Object itemUi = all.getUI();

        button.updateUI(); // as a theme switch does to every component in a window

        assertNotSame(menuUi, button.menuForTests().getUI());
        assertNotSame(itemUi, all.getUI());
    }
}
