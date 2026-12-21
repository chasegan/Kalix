---
title: "About Kalix"
---

# About Kalix

Kalix is a hydrologic modelling platform for catchment and river simulation. It focuses on core performance and technical usability. It is free and open source.

## Features

<div class="kx-cards" markdown>
<div class="kx-card-item" markdown>
#### Free forever
The open-source [MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/) licence keeps Kalix available and free.
</div>
<div class="kx-card-item" markdown>
#### Fast simulation
We benchmark simulation time as the engine changes. See the [speed plot](../code/index.md#latest-stats).
</div>
<div class="kx-card-item" markdown>
#### Any platform
Kalix runs on Linux, Mac and Windows.
</div>
<div class="kx-card-item" markdown>
#### Plain-text models
You can read, diff and version the [text-based model file](model-file-structure.md).
</div>
<div class="kx-card-item" markdown>
#### Proven hydrology
Kalix includes established rainfall-runoff models such as [Sacramento](sacramento.md), [GR4J](gr4j.md) and [AWBM](awbm.md).
</div>
<div class="kx-card-item" markdown>
#### Calibration
[Optimisation](optimisation.md) uses established algorithms: [DE](differential-evolution.md) and [SCE](sce.md).
</div>
<div class="kx-card-item" markdown>
#### Water management
Kalix models regulated rivers with [ordering](ordering.md), [storages](storage.md), users and [allocation](allocation-systems.md).
</div>
<div class="kx-card-item" markdown>
#### CLI and IDE
Kalix has a commandline application ([Kalix CLI](cli.md)) and a desktop application ([Kalix IDE](ide.md)).
</div>
<div class="kx-card-item" markdown>
#### Run management
Compare runs and observed data in the [Run Manager](ide.md#run-manager).
</div>
<div class="kx-card-item" markdown>
#### Python bindings
A [Python package](python.md) supports data-science workflows.
</div>
<div class="kx-card-item" markdown>
#### AI-supported development
The interfaces suit AI-supported model development.
</div>
</div>

## Model structure

Kalix models represent river systems as networks of nodes and links. A model steps on a constant timestep, typically daily but configurable.

<div class="kx-cards" markdown>
<div class="kx-card-item" markdown>
#### Nodes
Nodes are active elements that represent lumped river processes and modify the flow through the network.
</div>
<div class="kx-card-item" markdown>
#### Links
Links are passive elements that connect nodes and pass water from one node to the next.
</div>
</div>

## Resources

### For modellers

<div class="kx-cards" markdown>
<div class="kx-card-item" markdown>
#### Executables
See the [Downloads](../downloads.md) page.
</div>
<div class="kx-card-item" markdown>
#### Homepage
[kalix.org](https://kalix.org)
</div>
<div class="kx-card-item" markdown>
#### Licence
[Mozilla Public License 2.0](https://www.mozilla.org/en-US/MPL/2.0/)
</div>
</div>

### For developers

<div class="kx-cards" markdown>
<div class="kx-card-item" markdown>
#### Getting started
See [Getting started](https://github.com/chasegan/Kalix/wiki/Getting-started) on the GitHub wiki.
</div>
<div class="kx-card-item" markdown>
#### Source code
[github.com/chasegan/Kalix](https://github.com/chasegan/Kalix)
</div>
<div class="kx-card-item" markdown>
#### Task management
See the [project board](https://github.com/users/chasegan/projects/1/views/2) on GitHub.
</div>
<div class="kx-card-item" markdown>
#### Dev notes
See the [GitHub wiki](https://github.com/chasegan/Kalix/wiki).
</div>
</div>

## Example

This GR4J catchment drains to a routing reach:

```ini
[kalix]

[data]
./data/rex_mpot.csv
./data/rex_rain.csv

[node.my_gr4j_node]
type = gr4j
loc = -186.86, 316.11
area = 22.8
rain = data.rex_rain_csv.by_name.value
evap = data.rex_mpot_csv.by_name.value
params = 1999.996, 5.9991, 65.224, 0.380800
ds_1 = reach2

[node.reach2]
type = routing
loc = -150.24, 469.70
lag = 2

[outputs]
node.my_gr4j_node.dsflow
node.reach2.volume
node.reach2.dsflow
```

<figure markdown class="kx-figure--plain">
![](../assets/docs-about-kalix/image.png)
<figcaption>The Kalix IDE schematic of the example model shows my_gr4j_node flowing to reach2.</figcaption>
</figure>
