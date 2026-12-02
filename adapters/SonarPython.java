import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.sonar.check.Rule;
import org.sonar.plugins.python.api.*;
import org.sonar.plugins.python.api.project.configuration.ProjectConfiguration;
import org.sonar.plugins.python.api.tree.FunctionDef;
import org.sonar.plugins.python.api.tree.Tree;
import org.sonar.plugins.python.api.tree.Token;
import org.sonar.plugins.python.api.tree.LambdaExpression;
import org.sonar.python.tree.TreeUtils;
import org.sonar.python.SubscriptionVisitor;
import org.sonar.python.TestPythonVisitorRunner;
import org.sonar.python.caching.CacheContextImpl;
import org.sonar.python.checks.*;
import org.sonar.python.semantic.SymbolUtils;

class SonarPython {
  @Rule(key = "PhysicalFunctionLines")
  static class PhysicalFunctionLines extends PythonSubscriptionCheck {
    private final int limit;
    PhysicalFunctionLines(int limit) { this.limit = limit; }
    public void initialize(Context context) {
      context.registerSyntaxNodeConsumer(Tree.Kind.FUNCDEF, ctx -> {
        var fn = (FunctionDef) ctx.syntaxNode();
        var first = fn.asyncKeyword() != null ? fn.asyncKeyword() : fn.defKeyword();
        measure(ctx, first, fn.body());
      });
      context.registerSyntaxNodeConsumer(Tree.Kind.LAMBDA, ctx -> {
        var fn = (LambdaExpression) ctx.syntaxNode();
        measure(ctx, fn.lambdaKeyword(), fn.expression());
      });
    }
    private void measure(SubscriptionContext ctx, Token first, Tree body) {
      // A DEDENT can belong to a later line, outside the body.
      // ponytail: nested defs revisit tokens; walk just the right edge if profiling warrants it.
      var last = TreeUtils.nonWhitespaceTokens(body).getLast();
      int count = new TokenLocation(last).endLine() - first.line() + 1;
      if (count > limit) ctx.addIssue(first, "Function spans " + count + " physical lines (maximum " + limit + ").");
    }
  }

  public static void main(String[] args) throws Exception {
    var input = new InputStreamReader(System.in, StandardCharsets.UTF_8);
    var batch = JsonParser.parseReader(input).getAsJsonObject();
    var paths = new Gson().fromJson(batch.get("paths"), String[].class);
    var files = Arrays.stream(paths).map(File::new).map(File::getAbsoluteFile).toList();
    var root = new File("").getAbsoluteFile();
    var roots = TestPythonVisitorRunner.computePackageRoots(files, root);
    var symbols = TestPythonVisitorRunner.globalSymbols(files, roots);
    var subscriptions = new ArrayList<PythonSubscriptionCheck>();
    var visitors = new ArrayList<PythonCheck>();
    for (var entry : batch.getAsJsonObject("rules").entrySet()) {
      var options = entry.getValue().getAsJsonArray();
      PythonCheck check = switch (entry.getKey()) {
        case "PhysicalFunctionLines" -> new PhysicalFunctionLines(options.get(0).getAsInt());
        case "S3358" -> new NestedConditionalExpressionCheck();
        case "S1131" -> new TrailingWhitespaceCheck();
        case "S3776" -> {
          var c = new CognitiveComplexityFunctionCheck();
          c.setThreshold(options.get(0).getAsInt());
          yield c;
        }
        case "S1142" -> {
          var c = new TooManyReturnsCheck();
          c.max = options.get(0).getAsInt();
          yield c;
        }
        case "OneStatementPerLine" -> new ConfigurableStatementsPerLine(options.get(0).getAsInt());
        default -> throw new IllegalArgumentException("unknown Python check: " + entry.getKey());
      };
      if (check instanceof PythonSubscriptionCheck sub) subscriptions.add(sub);
      else visitors.add(check);
    }
    var output = new TreeMap<String, JsonArray>();
    for (int i = 0; i < paths.length; i++) {
      var file = files.get(i);
      var ctx = TestPythonVisitorRunner.createContext(file, root, SymbolUtils.pythonPackageName(file, roots), symbols,
          CacheContextImpl.dummyCache(), new ProjectConfiguration());
      for (var check : visitors) check.scanFile(ctx);
      SubscriptionVisitor.analyze(subscriptions, ctx);
      var rows = new JsonArray();
      for (var issue : ctx.getIssues()) {
        var loc = issue.primaryLocation();
        var row = new JsonObject();
        row.addProperty("rule", "python:" + issue.check().getClass().getAnnotation(Rule.class).key());
        row.addProperty("message", loc.message());
        if (loc.startLineOffset() != IssueLocation.UNDEFINED_OFFSET) {
          row.addProperty("startLine", loc.startLine()); row.addProperty("startColumn", loc.startLineOffset());
          row.addProperty("endLine", loc.endLine()); row.addProperty("endColumn", loc.endLineOffset());
        } else if (loc.startLine() != IssueLocation.UNDEFINED_LINE) row.addProperty("line", loc.startLine());
        rows.add(row);
      }
      output.put(paths[i], rows);
    }
    System.out.println(new Gson().toJson(output));
  }
}
