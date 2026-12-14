package audit;

import com.google.gson.Gson;
import com.intellij.ide.impl.OpenProjectTask;
import com.intellij.openapi.application.ApplicationManager;
import com.intellij.openapi.application.ApplicationStarter;
import com.intellij.openapi.options.ShowSettingsUtil;
import com.intellij.openapi.project.ex.ProjectManagerEx;
import com.intellij.openapi.wm.ToolWindowManager;
import com.intellij.openapi.wm.WindowManager;
import java.awt.*;
import java.awt.image.BufferedImage;
import java.nio.file.*;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import javax.imageio.ImageIO;
import javax.swing.*;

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

  @Override
  public void main(List<String> args) {
    ApplicationManager.getApplication().executeOnPooledThread(() -> {
      try {
        var out = Path.of(args.get(1));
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
                dialog.dispatchEvent(new java.awt.event.WindowEvent(dialog, java.awt.event.WindowEvent.WINDOW_CLOSING));
              }
            }
          });
          Thread.sleep(500);
        }
        Files.writeString(out, new Gson().toJson(result));
        System.exit(0);
      } catch (Throwable error) {
        error.printStackTrace();
        System.exit(1);
      }
    });
  }
}
