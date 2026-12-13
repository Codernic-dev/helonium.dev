// SPDX-License-Identifier: Apache-2.0
package main

import (
	"fmt"
	"os"
	"time"
)

//go:noinline
func runLoop(n int64) int64 {
	var acc int64 = 1
	for i := int64(0); i < n; i++ {
		acc = (acc*1103515245 + 12345 + i) % 2147483647
	}
	return acc
}

func main() {
	t0 := time.Now()
	res := runLoop(200_000_000)
	dt := time.Since(t0).Nanoseconds()
	if res == 0 {
		os.Exit(1)
	}
	fmt.Println(dt)
}
