import { Header } from "../ui/Header";

export function HelpPage() {
  return (
    <div className="page help-page">
      <Header title="Help" />
      <main>
        <h2>What is what</h2>
        <dl>
          <dt>Project</dt>
          <dd>Where the files of a job are, and what is particular to it. Edit it under <a href="/settings">Settings</a>.</dd>
          <dt>Block</dt>
          <dd>
            One thing to do to a set of files, such as a report or an export. Blocks come from the script library;
            your own are under <a href="/blocks">Blocks</a>. A block marked <em>changes models</em> saves,
            synchronises or moves files.
          </dd>
          <dt>Flow</dt>
          <dd>
            Blocks run from the top, on any project. Make them under <a href="/flows">Flows</a>. Library flows come
            with the script library; change one and save it under your own name.
          </dd>
          <dt>Live session</dt>
          <dd>
            Revit keeps one file open so that scripts can be tried without opening it again. Changes are rolled back
            unless you keep them; saving and files a script writes are not undone. A script which works can become a
            block.
          </dd>
        </dl>
        <h2>Scripts before and after</h2>
        <p>
          A block can run a script outside Revit before anything else; if it fails, no file is opened. One run
          afterwards is skipped if no file succeeded or the run was stopped, unless the block says to run it even
          then. It gets each file and how it went from <code>rbp.results()</code>. Cancelling a run runs neither.
        </p>
        <h2>Running something</h2>
        <p>
          On <a href="/">Status</a>, open a project and press Run. The project is checked first and the question
          lists the files. Nothing starts until you agree. Runs wait in the queue if Revit is busy.
        </p>
        <h2>When a run fails</h2>
        <p>
          Failed runs have a red line. Open the row: the failed files come first, each with its message and console.
          <em> Run the unsuccessful again</em> repeats only those. Check first what a half finished change left behind.
        </p>
        <h2>Keys on the Flows page</h2>
        <dl>
          <dt>Ctrl+S</dt><dd>Save the flow.</dd>
          <dt>Ctrl+Z</dt><dd>Undo a change to the steps.</dd>
          <dt>Alt+↑, Alt+↓</dt><dd>Move the step which has the focus.</dd>
        </dl>
        <h2>The access token</h2>
        <p>
          Watching needs none. To run or change anything, open the address the server printed when it started, or
          give the token when asked; it is in the file <code>token</code> in the server's data folder.
        </p>
      </main>
    </div>
  );
}
