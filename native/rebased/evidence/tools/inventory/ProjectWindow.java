package audit;

import com.google.gson.Gson;
import com.intellij.ide.actions.ShowSettingsUtilImpl;
import com.intellij.ide.impl.OpenProjectTask;
import com.intellij.ide.plugins.PluginManager;
import com.intellij.ide.trustedProjects.TrustedProjects;
import com.intellij.openapi.actionSystem.ActionGroup;
import com.intellij.openapi.actionSystem.ActionManager;
import com.intellij.openapi.actionSystem.ActionToolbar;
import com.intellij.openapi.actionSystem.AnAction;
import com.intellij.openapi.actionSystem.Presentation;
import com.intellij.openapi.actionSystem.SeparatorAction;
import com.intellij.openapi.actionSystem.impl.ActionButton;
import com.intellij.openapi.actionSystem.impl.ActionToolbarImpl;
import com.intellij.openapi.application.ApplicationManager;
import com.intellij.openapi.application.ApplicationStarter;
import com.intellij.openapi.keymap.KeymapManager;
import com.intellij.openapi.options.Configurable;
import com.intellij.openapi.options.SearchableConfigurable;
import com.intellij.openapi.options.ShowSettingsUtil;
import com.intellij.openapi.options.ex.ConfigurableWrapper;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.project.ex.ProjectManagerEx;
import com.intellij.openapi.vcs.changes.Change;
import com.intellij.openapi.wm.ToolWindowManager;
import com.intellij.openapi.wm.WindowManager;
import com.intellij.ui.icons.CachedImageIcon;
import java.awt.Component;
import java.awt.Container;
import java.awt.Window;
import java.awt.event.WindowEvent;
import java.awt.image.BufferedImage;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.TreeMap;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BooleanSupplier;
import javax.imageio.ImageIO;
import javax.swing.JCheckBox;
import javax.swing.JDialog;
import javax.swing.JTable;
import javax.swing.JTree;
import javax.swing.SwingUtilities;
import javax.swing.tree.DefaultMutableTreeNode;

public final class ProjectWindow implements ApplicationStarter {
  @Override
  public boolean isHeadless() { return false; }

  private static void snapshot(Component component, Path path) {
    try {
      var image = new BufferedImage(component.getWidth()*2, component.getHeight()*2, BufferedImage.TYPE_INT_RGB);
      var graphics = image.createGraphics();
      graphics.scale(2, 2);
      component.printAll(graphics);
      graphics.dispose();
      ImageIO.write(image, "png", path.toFile());
    }
    catch (Exception e) { throw new RuntimeException(e); }
  }

  private static void inspect(Component component, Map<String,Object> result) {
    if (!component.isShowing()) return;
    if (component instanceof JTree tree) {
      result.put("font", tree.getFont().toString());
      result.put("rowHeight", tree.getRowHeight());
      for (int i = 0; i < Math.min(30,tree.getRowCount()); i++) {
        result.put("row" + i, tree.getRowBounds(i).toString());
      }
    }
    if (component instanceof Container container) {
      for (var child : container.getComponents()) inspect(child, result);
    }
  }

  private static void pages(Configurable[] entries, List<String> parents, List<Map<String, Object>> output) {
    for (var entry : entries) {
      var row = new TreeMap<String, Object>();
      var path = new ArrayList<>(parents);
      path.add(entry.getDisplayName());
      row.put("path", path);
      if (entry instanceof SearchableConfigurable page) row.put("id", page.getId());
      if (entry instanceof ConfigurableWrapper wrapper) {
        var ep = wrapper.getExtensionPoint();
        row.put("plugin", ep.getPluginDescriptor().getPluginId().getIdString());
        row.put("class", ep.getDeclaredConfigurableClassName());
        row.put("provider", ep.providerClass);
      }
      else {
        row.put("class", entry.getClass().getName());
      }
      output.add(row);
      if (entry instanceof Configurable.Composite group) pages(group.getConfigurables(), path, output);
    }
  }

  private static Map<String, Object> windows(Project project) {
    var manager = ToolWindowManager.getInstance(project);
    var result = new TreeMap<String, Object>();
    for (var id : manager.getToolWindowIds()) {
      var tool = manager.getToolWindow(id);
      if (tool == null) continue;
      var row = new TreeMap<String, Object>();
      row.put("anchor", tool.getAnchor().toString());
      row.put("available", tool.isAvailable());
      row.put("visible", tool.isVisible());
      row.put("stripe", tool.getStripeTitle());
      row.put("button", tool.isShowStripeButton());
      var contents = tool.getContentManagerIfCreated();
      if (contents != null) {
        var names = new ArrayList<String>();
        for (var content : contents.getContents()) names.add(content.getDisplayName());
        row.put("tabs", names);
        var selected = contents.getSelectedContent();
        if (selected != null) row.put("component", selected.getComponent().getClass().getName());
      }
      result.put(id, row);
    }
    return result;
  }

  private static Map<String, Object> describe(AnAction action, Presentation presentation) {
    var row = new TreeMap<String, Object>();
    var id = ActionManager.getInstance().getId(action);
    row.put("id", id);
    row.put("class", action.getClass().getName());
    row.put("kind", action instanceof ActionGroup ? "group" : "action");
    row.put("text", presentation.getText());
    row.put("thread", action.getActionUpdateThread().name());
    var plugin = PluginManager.getPluginByClass(action.getClass());
    if (plugin != null) row.put("class_plugin", plugin.getPluginId().getIdString());
    var icon = presentation.getIcon();
    if (icon instanceof CachedImageIcon cached) row.put("icon", cached.getOriginalPath());
    else if (icon != null) row.put("icon_class", icon.getClass().getName());
    var shortcuts = action.getShortcutSet().getShortcuts();
    row.put("shortcuts", Arrays.stream(shortcuts).map(Object::toString).toList());
    return row;
  }

  private static void buttons(Component component, Map<AnAction, ActionButton> result) {
    if (!component.isShowing()) return;
    if (component instanceof ActionButton button) result.put(button.getAction(), button);
    if (component instanceof Container container && !(component instanceof ActionToolbar)) {
      for (var child : container.getComponents()) buttons(child, result);
    }
  }

  private static void inspectBars(Component component, List<Map<String, Object>> result) {
    if (!component.isShowing()) return;
    if (component instanceof ActionToolbar bar && bar.hasVisibleActions()) {
      var row = new TreeMap<String, Object>();
      row.put("place", bar.getPlace());
      row.put("group", ActionManager.getInstance().getId(bar.getActionGroup()));
      row.put("class", bar.getActionGroup().getClass().getName());
      var controls = new IdentityHashMap<AnAction, ActionButton>();
      for (var child : bar.getComponent().getComponents()) buttons(child, controls);
      var actions = new ArrayList<Object>();
      for (var action : bar.getActions()) {
        if (action instanceof SeparatorAction) continue;
        var button = controls.get(action);
        Presentation presentation = null;
        if (button != null) presentation = button.getPresentation();
        else if (bar instanceof ActionToolbarImpl impl) presentation = impl.getPresentation(action);
        var item = describe(action, presentation != null ? presentation : action.getTemplatePresentation());
        if (presentation != null) {
          item.put("enabled", presentation.isEnabled());
          item.put("visible", presentation.isVisible());
        }
        item.put("button", button != null && !button.getVisibleRect().isEmpty());
        actions.add(item);
      }
      row.put("items", actions);
      if (!actions.isEmpty()) result.add(row);
    }
    if (component instanceof Container container) {
      for (var child : container.getComponents()) inspectBars(child, result);
    }
  }

  private static void selection(Component component, List<Map<String, Object>> result) {
    if (!component.isShowing()) return;
    if (component instanceof JTree tree) {
      var row = new TreeMap<String, Object>();
      row.put("class", tree.getClass().getName());
      row.put("count", tree.getSelectionCount());
      var selected = tree.getLastSelectedPathComponent();
      if (selected != null) row.put("node", selected.getClass().getName());
      if (selected instanceof DefaultMutableTreeNode node &&
          node.getUserObject() instanceof Change change && change.getAfterRevision() != null) {
        row.put("file", change.getAfterRevision().getFile().getName());
      }
      result.add(row);
    }
    if (component instanceof JTable table && table.getClass().getName().endsWith("GraphTable")) {
      result.add(new TreeMap<>(Map.of("class", table.getClass().getName(), "count", table.getSelectedRowCount())));
    }
    if (component instanceof Container container) {
      for (var child : container.getComponents()) selection(child, result);
    }
  }

  private static boolean selectCommit(Component component) {
    if (!component.isShowing()) return false;
    if (component instanceof JTable table && table.getClass().getName().endsWith("GraphTable") && table.getRowCount() == 1) {
      table.setRowSelectionInterval(0, 0);
      table.requestFocusInWindow();
      return true;
    }
    if (component instanceof Container container) {
      for (var child : container.getComponents()) {
        if (selectCommit(child)) return true;
      }
    }
    return false;
  }

  private static Map<String, Object> surface(Project project) {
    var state = new TreeMap<String, Object>();
    var frame = WindowManager.getInstance().getFrame(project);
    var bars = new ArrayList<Map<String, Object>>();
    inspectBars(frame.getRootPane(), bars);
    state.put("toolbars", bars);
    state.put("windows", windows(project));
    var selections = new ArrayList<Map<String, Object>>();
    selection(frame.getRootPane(), selections);
    state.put("selection", selections);
    return state;
  }

  private enum Target { CHECK, GROUP, FILE }

  private static JTree changeTree(Component component, Target target) {
    if (!component.isShowing()) return null;
    if (component instanceof JTree tree) {
      var selected = -1;
      var other = false;
      for (int i = 0; i < Math.min(100, tree.getRowCount()); i++) {
        var path = tree.getPathForRow(i);
        if (path.getLastPathComponent() instanceof DefaultMutableTreeNode node &&
            node.getUserObject() instanceof Change change && change.getAfterRevision() != null) {
          var name = change.getAfterRevision().getFile().getName();
          if ("display.ini".equals(name)) selected = i;
          if ("main.rs".equals(name)) other = true;
        }
        if (tree.isCollapsed(path)) tree.expandPath(path);
      }
      if (selected >= 0 && other) {
        if (target != Target.CHECK) {
          var path = tree.getPathForRow(selected);
          if (target == Target.GROUP) path = path.getParentPath();
          tree.setSelectionPath(path);
          tree.scrollPathToVisible(path);
          tree.requestFocusInWindow();
        }
        return tree;
      }
    }
    if (component instanceof Container container) {
      for (var child : container.getComponents()) {
        var result = changeTree(child, target);
        if (result != null) return result;
      }
    }
    return null;
  }

  private static void waitUntil(String stage, BooleanSupplier ready) throws Exception {
    System.out.println("Waiting for " + stage);
    for (int i = 0; i < 100; i++) {
      var done = new AtomicBoolean();
      SwingUtilities.invokeAndWait(() -> done.set(ready.getAsBoolean()));
      if (done.get()) return;
      Thread.sleep(200);
    }
    throw new IllegalStateException("Timeout at " + stage);
  }

  private static boolean containsCheckBox(Component component, String text) {
    if (!component.isShowing()) return false;
    if (component instanceof JCheckBox box && text.equals(box.getText())) return true;
    if (component instanceof Container container) {
      for (var child : container.getComponents()) {
        if (containsCheckBox(child, text)) return true;
      }
    }
    return false;
  }

  private static void settingsPreview(Project project, Path out, String id, String label) throws Exception {
    SwingUtilities.invokeLater(() -> ShowSettingsUtilImpl.showSettingsDialog(project, id, null));
    var shown = new AtomicReference<JDialog>();
    waitUntil(id, () -> {
      for (var window : Window.getWindows()) {
        if (window instanceof JDialog dialog && dialog.isShowing() && dialog.getTitle().contains("Settings") &&
            containsCheckBox(dialog.getRootPane(), label)) {
          shown.set(dialog);
          return true;
        }
      }
      return false;
    });
    Thread.sleep(600);
    SwingUtilities.invokeAndWait(() -> {
      var dialog = shown.get();
      snapshot(dialog.getRootPane(), out.resolveSibling("context-" + id + ".png"));
      dialog.dispatchEvent(new WindowEvent(dialog, WindowEvent.WINDOW_CLOSING));
    });
    waitUntil("close " + id, () -> !shown.get().isShowing());
  }

  private static void context(Path out) throws Exception {
    var root = out.resolveSibling("project-sample");
    if (!root.getParent().equals(Path.of("").toAbsolutePath()) || Files.isSymbolicLink(root) ||
        !Files.isRegularFile(root.resolve("display.ini")) || !Files.isRegularFile(root.resolve("project-sample.iml"))) {
      throw new IllegalArgumentException("Missing temporary project");
    }
    System.out.println("Opening fixture");
    TrustedProjects.setProjectTrusted(root, true);
    var project = Objects.requireNonNull(ProjectManagerEx.getInstanceEx().openProject(root, OpenProjectTask.build()));
    var data = new TreeMap<String, Object>();
    var manager = ToolWindowManager.getInstance(project);
    waitUntil("Git and Commit", () -> {
      var tool = manager.getToolWindow("Commit");
      if (tool == null || !tool.isAvailable()) return false;
      if (!tool.isVisible()) tool.activate(null);
      return changeTree(tool.getComponent(), Target.CHECK) != null;
    });
    Thread.sleep(1500);
    SwingUtilities.invokeAndWait(() -> {
      data.put("keymap", KeymapManager.getInstance().getActiveKeymap().getName());
      changeTree(manager.getToolWindow("Commit").getComponent(), Target.GROUP);
      var pages = new ArrayList<Map<String, Object>>();
      for (var group : ShowSettingsUtilImpl.getConfigurableGroups(project, true)) {
        pages(group.getConfigurables(), List.of(), pages);
      }
      data.put("settings", pages);
    });
    Thread.sleep(900);
    SwingUtilities.invokeAndWait(() -> data.put("commit", surface(project)));
    waitUntil("Log", () -> selectCommit(WindowManager.getInstance().getFrame(project).getRootPane()));
    Thread.sleep(1200);
    SwingUtilities.invokeAndWait(() -> {
      data.put("log", surface(project));
      manager.getToolWindow("Project").activate(null);
    });
    waitUntil("Project", () -> manager.getToolWindow("Project").isVisible());
    Thread.sleep(1200);
    SwingUtilities.invokeAndWait(() -> {
      data.put("project", surface(project));
      manager.getToolWindow("Commit").activate(null);
    });
    var tree = new AtomicReference<JTree>();
    waitUntil("select display.ini", () -> {
      tree.set(changeTree(manager.getToolWindow("Commit").getComponent(), Target.FILE));
      return tree.get() != null;
    });
    Thread.sleep(1200);
    SwingUtilities.invokeAndWait(() -> {
      data.put("selected", surface(project));
      var actions = ActionManager.getInstance();
      actions.tryToExecute(actions.getAction("Diff.ShowDiff"), null, tree.get(), "ChangesViewToolbar", true);
    });
    waitUntil("Diff toolbar", () -> {
      var bars = new ArrayList<Map<String, Object>>();
      inspectBars(WindowManager.getInstance().getFrame(project).getRootPane(), bars);
      return bars.stream().anyMatch(bar -> "DiffToolbar".equals(bar.get("place")));
    });
    Thread.sleep(1200);
    SwingUtilities.invokeAndWait(() -> {
      data.put("diff", surface(project));
      manager.getToolWindow("Version Control").activate(null);
    });
    waitUntil("Git", () -> manager.getToolWindow("Version Control").isVisible());
    Thread.sleep(1200);
    SwingUtilities.invokeAndWait(() -> data.put("git", surface(project)));
    settingsPreview(project, out, "diff.base", "Go to the next file after reaching last change");
    settingsPreview(project, out, "diff.external", "Enable external tools");
    Files.writeString(out, new Gson().toJson(data));
  }

  @Override
  public void main(List<String> args) {
    ApplicationManager.getApplication().executeOnPooledThread(() -> {
      try {
        var out = Path.of(args.get(1));
        if (out.endsWith("context.json")) {
          context(out);
          System.exit(0);
          return;
        }
        var root = out.resolveSibling("project-sample");
        var idea = Files.createDirectories(root.resolve(".idea"));
        Files.createDirectories(root.resolve("docs"));
        Files.createDirectories(root.resolve("src/nested"));
        Files.writeString(root.resolve("README.md"), "# Project sample");
        Files.writeString(root.resolve("src/main.rs"), "fn main() {}\n");
        Files.writeString(root.resolve("src/local.txt"), "untracked\n");
        Files.writeString(root.resolve("docs/notes.md"), "# Notes\n");
        Files.writeString(idea.resolve("modules.xml"), "<project version=\"4\"><component name=\"ProjectModuleManager\"><modules><module fileurl=\"file://$PROJECT_DIR$/.idea/project-sample.iml\" filepath=\"$PROJECT_DIR$/.idea/project-sample.iml\"/></modules></component></project>");
        Files.writeString(idea.resolve("project-sample.iml"), "<module type=\"EMPTY_MODULE\" version=\"4\"><component name=\"NewModuleRootManager\"><content url=\"file://$MODULE_DIR$\"/></component></module>");
        var project = ProjectManagerEx.getInstanceEx().openProject(root, OpenProjectTask.build());
        var result = new TreeMap<String,Object>();
        for (int i = 0; i < 60; i++) {
          Thread.sleep(500);
          SwingUtilities.invokeAndWait(() -> {
            var manager = ToolWindowManager.getInstance(project);
            var tool = manager.getToolWindow("Project");
            if (tool != null && !tool.isVisible()) tool.activate(null);
            result.put("registered", manager.getToolWindowIds());
            result.put("visible", tool != null && tool.isVisible());
          });
          if (Boolean.TRUE.equals(result.get("visible"))) break;
        }
        Thread.sleep(4000);
        SwingUtilities.invokeAndWait(() -> {
          var frame = WindowManager.getInstance().getFrame(project);
          var tool = ToolWindowManager.getInstance(project).getToolWindow("Project");
          if (tool != null && tool.isVisible()) {
            inspect(tool.getComponent(),result);
            snapshot(tool.getComponent(), out.resolveSibling("tree-tool.png"));
          }
          if (frame!=null) snapshot(frame.getRootPane(), out.resolveSibling("tree-frame.png"));
        });
        for (String name : List.of("Appearance", "Color Scheme", "Font", "Commit")) {
          SwingUtilities.invokeLater(() -> ShowSettingsUtil.getInstance().showSettingsDialog(project, name));
          Thread.sleep(3500);
          SwingUtilities.invokeAndWait(() -> {
            for (Window window : Window.getWindows()) {
              if (window instanceof JDialog dialog && dialog.isShowing() && dialog.getTitle().contains("Settings")) {
                snapshot(dialog.getRootPane(), out.resolveSibling("tree-" + name.replace(' ', '-') + ".png"));
                dialog.dispatchEvent(new WindowEvent(dialog, WindowEvent.WINDOW_CLOSING));
              }
            }
          });
          Thread.sleep(500);
        }
        Files.writeString(out, new Gson().toJson(result));
        System.exit(0);
      }
      catch (Throwable error) {
        com.intellij.diagnostic.ControlFlowExceptionsKt.rethrowControlFlowException(error);
        error.printStackTrace();
        System.exit(1);
      }
    });
  }
}
