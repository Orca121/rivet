package audit;

import com.google.gson.Gson;
import com.intellij.ide.ui.LafManager;
import com.intellij.openapi.application.ApplicationStarter;
import com.intellij.openapi.editor.colors.ColorKey;
import com.intellij.openapi.editor.colors.EditorColorsManager;
import com.intellij.openapi.editor.colors.TextAttributesKey;
import java.awt.Color;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.ArrayList;
import javax.swing.UIManager;
import javax.swing.SwingUtilities;

public final class Appearance implements ApplicationStarter {
  @Override
  public boolean isHeadless() {
    return false;
  }

  private static void put(Map<String, Object> values, String name, Color color) {
    if (color != null) values.put(name, String.format("%06X", color.getRGB() & 0xffffff));
  }

  @Override
  public void main(List<String> args) {
    try {
      var data = new TreeMap<String, Object>();
      var manager = EditorColorsManager.getInstance();
      data.put("active", manager.getGlobalScheme().getName());
      var schemes = new TreeMap<String, Object>();
      for (var scheme : manager.getAllSchemes()) {
        var palette = new TreeMap<String, Object>();
        put(palette, "background", scheme.getDefaultBackground());
        put(palette, "foreground", scheme.getDefaultForeground());
        palette.put("font", scheme.getEditorFontName());
        palette.put("size", scheme.getEditorFontSize());
        palette.put("line_spacing", scheme.getLineSpacing());
        for (var name : List.of("CARET_ROW_COLOR", "LINE_NUMBERS_COLOR", "GUTTER_BACKGROUND", "SELECTION_BACKGROUND",
                                "SELECTION_FOREGROUND", "LINE_NUMBER_ON_CARET_ROW_COLOR", "CARET_COLOR",
                                "ADDED_LINES_COLOR", "DELETED_LINES_COLOR", "MODIFIED_LINES_COLOR",
                                "WHITESPACES_MODIFIED_LINES_COLOR")) {
          put(palette, name, scheme.getColor(ColorKey.find(name)));
        }
        for (var name : List.of("DEFAULT_KEYWORD", "DEFAULT_LINE_COMMENT", "DEFAULT_STRING", "DEFAULT_NUMBER",
                                "DEFAULT_FUNCTION_DECLARATION", "TEXT_SEARCH_RESULT_ATTRIBUTES",
                                "DIFF_INSERTED", "DIFF_DELETED", "DIFF_MODIFIED", "DIFF_CONFLICT")) {
          var attrs = scheme.getAttributes(TextAttributesKey.find(name));
          if (attrs != null) {
            put(palette, name, attrs.getForegroundColor());
            put(palette, name + "_BG", attrs.getBackgroundColor());
            if (name.equals("TEXT_SEARCH_RESULT_ATTRIBUTES")) {
              put(palette, name + "_STRIPE", attrs.getErrorStripeColor());
            }
          }
        }
        schemes.put(scheme.getName(), palette);
      }
      data.put("schemes", schemes);
      var themes = new TreeMap<String, Object>();
      var laf = LafManager.getInstance();
      var installed = laf.getInstalledThemes().iterator();
      while (installed.hasNext()) {
        var theme = installed.next();
        themes.put(theme.getId(), Map.of("name", theme.getName(), "dark", theme.isDark()));
      }
      data.put("themes", themes);
      var visible = new ArrayList<Object>();
      Runnable inspect = () -> {
        var model = laf.getLafComboBoxModel();
        for (int i = 0; i < model.getSize(); i++) {
          var ref = model.getElementAt(i);
          var theme = laf.findLaf(ref.themeId);
          var row = new TreeMap<String, Object>();
          row.put("name", ref.name);
          row.put("id", ref.themeId);
          row.put("scheme", theme.getEditorSchemeId());
          laf.setCurrentLookAndFeel(theme, true);
          for (var key : List.of("Panel.background", "Tree.background", "Tree.foreground",
              "Tree.selectionBackground", "Tree.selectionInactiveBackground", "Tree.selectionForeground",
              "SearchField.errorForeground", "Label.errorForeground",
              "Label.foreground", "Label.disabledForeground", "Label.infoForeground", "EditorPane.background",
              "Separator.foreground", "MainToolbar.background", "ToolWindow.Header.background",
              "Button.background", "Button.default.startBackground", "Component.borderColor",
              "Component.focusColor", "List.selectionBackground", "List.hoverBackground", "Table.background",
              "VersionControl.FileStatus.MODIFIED", "VersionControl.FileStatus.UNKNOWN")) {
            put(row, key, UIManager.getColor(key));
          }
          for (var key : List.of("Tree.rowHeight", "Tree.leftChildIndent", "Tree.rightChildIndent", "Tree.font",
              "Label.font", "Button.font", "Table.font", "Table.rowHeight", "List.rowHeight")) {
            row.put(key, String.valueOf(UIManager.get(key)));
          }
          visible.add(row);
        }
      };
      if (SwingUtilities.isEventDispatchThread()) inspect.run();
      else SwingUtilities.invokeAndWait(inspect);
      data.put("visible", visible);
      Files.writeString(Path.of(args.get(1)), new Gson().toJson(data));
      System.exit(0);
    }
    catch (Throwable error) {
      error.printStackTrace();
      System.exit(1);
    }
  }
}
