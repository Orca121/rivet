package audit;

import com.google.gson.Gson;
import com.intellij.ide.plugins.ContentModuleDescriptor;
import com.intellij.ide.plugins.PluginManager;
import com.intellij.ide.plugins.PluginManagerCore;
import com.intellij.openapi.actionSystem.*;
import com.intellij.openapi.application.ApplicationManager;
import com.intellij.openapi.application.ApplicationStarter;
import com.intellij.openapi.extensions.ExtensionsArea;
import com.intellij.openapi.keymap.KeymapManager;
import com.intellij.openapi.options.ConfigurableEP;
import com.intellij.openapi.project.ProjectManager;
import com.intellij.openapi.wm.ToolWindowEP;
import java.nio.file.*;
import java.util.*;

public final class Inventory implements ApplicationStarter {
  private static void inspect(ExtensionsArea area, String scope, Map<String, Object> result) {
    var points = new TreeMap<String, Object>();
    area.getNameToPointMap().forEach((name, point) -> points.put(name, Map.of(
        "plugin", point.getPluginDescriptor().getPluginId().getIdString(), "registrations", point.size())));
    result.put(scope + "_points", points);
    var pages = new ArrayList<Object>();
    for (var entry : area.getExtensionPoint("com.intellij." + scope + "Configurable").getExtensionList()) {
      if (!(entry instanceof ConfigurableEP<?> page)) continue;
      var row = new TreeMap<String, Object>();
      row.put("id", page.id);
      row.put("parent", page.parentId);
      row.put("plugin", page.getPluginDescriptor().getPluginId().getIdString());
      row.put("class", page.getDeclaredConfigurableClassName());
      row.put("provider", page.providerClass);
      row.put("key", page.key);
      row.put("title", page.displayName);
      row.put("dynamic", page.dynamic);
      pages.add(row);
    }
    result.put(scope + "_settings", pages);
  }

  @Override
  public void main(List<String> args) {
    try {
      var result = new TreeMap<String, Object>();
      var plugins = new TreeSet<String>();
      var modules = new TreeMap<String, String>();
      for (var plugin : PluginManagerCore.getLoadedPlugins()) {
        if (plugin.isBundled()) plugins.add(plugin.getPluginId().getIdString());
      }
      for (var module : PluginManagerCore.getPluginSet().getEnabledModules()) {
        if (module instanceof ContentModuleDescriptor content) {
          modules.put(content.getModuleNameString(), content.getPluginId().getIdString());
        }
      }
      result.put("plugins", plugins);
      result.put("modules", modules);
      var area = ApplicationManager.getApplication().getExtensionArea();
      inspect(area, "application", result);
      inspect(ProjectManager.getInstance().getDefaultProject().getExtensionArea(), "project", result);
      var windows = new ArrayList<Object>();
      for (var window : ToolWindowEP.EP_NAME.getExtensionList()) {
        var row = new TreeMap<String, Object>();
        row.put("id", window.id);
        row.put("factory", window.factoryClass);
        row.put("plugin", window.getPluginDescriptor().getPluginId().getIdString());
        row.put("anchor", window.anchor);
        row.put("icon", window.icon);
        row.put("condition", window.conditionClass);
        windows.add(row);
      }
      result.put("tool_windows", windows);
      var keymap = KeymapManager.getInstance().getActiveKeymap();
      result.put("keymap", keymap.getName());
      var manager = ActionManager.getInstance();
      var actions = new TreeMap<String, Object>();
      for (var id : new TreeSet<>(manager.getActionIdList(""))) {
        var row = new TreeMap<String, Object>();
        actions.put(id, row);
        try {
          var action = Objects.requireNonNull(manager.getAction(id));
          row.put("kind", action instanceof ActionGroup ? "group" : "action");
          row.put("class", action.getClass().getName());
          var plugin = PluginManager.getPluginByClass(action.getClass());
          if (plugin != null) row.put("class_plugin", plugin.getPluginId().getIdString());
          row.put("text", action.getTemplatePresentation().getText());
          row.put("shortcuts", Arrays.stream(keymap.getShortcuts(id)).map(Object::toString).toList());
          row.put("thread", action.getActionUpdateThread().name());
          if (action instanceof ActionGroup group) {
            row.put("children", Arrays.stream(group.getChildren(null))
                .filter(child -> !(child instanceof SeparatorAction))
                .map(child -> Objects.requireNonNullElse(manager.getId(child), child.getClass().getName())).toList());
          }
        }
        catch (RuntimeException | LinkageError | AssertionError error) {
          row.put("error", error.getClass().getName());
        }
      }
      result.put("actions", actions);
      Files.writeString(Path.of(args.get(1)), new Gson().toJson(result));
      System.exit(0);
    }
    catch (Throwable error) {
      error.printStackTrace();
      System.exit(1);
    }
  }
}
