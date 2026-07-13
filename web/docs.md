---
layout: default
title: Docs
permalink: /docs/
---

# Documentation

<ul class="docs-index">
{% assign docs = site.docs | sort: "title" %}
{% for doc in docs %}
  <li><a href="{{ doc.url | relative_url }}">{{ doc.title }}</a></li>
{% endfor %}
</ul>
