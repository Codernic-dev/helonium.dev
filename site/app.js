// Copyright (c) 2026 Tadeop.
// SPDX-License-Identifier: Apache-2.0

document.querySelectorAll(".tab").forEach(function (btn) {
  btn.addEventListener("click", function () {
    document.querySelectorAll(".tab").forEach(function (b) {
      b.classList.remove("active");
    });
    document.querySelectorAll(".code-box").forEach(function (box) {
      box.classList.add("hidden");
    });
    btn.classList.add("active");
    var target = document.getElementById("code-" + btn.getAttribute("data-tab"));
    if (target) {
      target.classList.remove("hidden");
    }
  });
});
