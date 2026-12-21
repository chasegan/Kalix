---
title: "Specifying the Kalix binary path in KalixIDE"
---

# Specifying the Kalix binary path in KalixIDE

**Kalix IDE** depends on the **kalix** CLI program (“kalix.exe” on Windows) for many things, including running models. To specify the path to the kalix binary you want, follow the steps below.

1. Open Kalix IDE and go to the “File” > “Preferences” > “Simulation” > “Kalix” section. This is where you specify where Kalix IDE looks for the kalix CLI program.

2. By default, Kalix IDE looks in its local path. Press the “Test” button to check whether Kalix IDE can find the CLI program.

3. If Kalix IDE finds the CLI program, it shows a green tick, the version it found and the location. If you are happy with the version, no further setup is needed.

4. If Kalix IDE cannot find the CLI program, click the “Add” button to locate it yourself. Then press the “Test” button to confirm the connection. The location is saved in your user preferences file, so you should not have to set it again.

<figure markdown>
![](../assets/docs-using-kalix-binary-path/image.png)
<figcaption>Preferences &gt; Simulation &gt; Kalix: (1) the Kalix page, (2) Test, (3) the status and path found, (4) Add to choose a folder.</figcaption>
</figure>
